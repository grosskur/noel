//! One FSEvents stream per registration. A stream covers whole trees.
//! Only directories selected by the project (and newly created ones)
//! are of interest, and the server knows them by their original names.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString, c_char, c_void};
use std::fs;
use std::io::Write;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};

use fsevent_sys::core_foundation::*;
use fsevent_sys::*;
use noel_lsp::transport::Waker;
use unicode_normalization::UnicodeNormalization;

use super::{Change, ServerId};

pub(super) struct Directory {
    path: PathBuf,
    names: HashSet<PathBuf>,
}

impl Directory {
    fn change(&mut self, name: &Path, event: &Event) -> Option<u8> {
        let name = key(name);
        if event.gone {
            self.names.remove(&name);
            return Some(3);
        }
        if !event.created && !event.renamed && !event.modified {
            return None;
        }
        // FSEvents can keep ItemCreated set through several writes.
        // Only the first appearance of the name is a creation.
        let new = self.names.insert(name);
        if new && (event.created || event.renamed) {
            Some(1)
        } else if event.modified || event.renamed || event.removed {
            // Renaming over an existing file is an atomic replacement.
            Some(2)
        } else {
            None
        }
    }
}

/// Use the directory entries for a rename. On a case-insensitive volume
/// a lookup of the old spelling can still succeed after a case-only move.
fn names(dir: &Path) -> HashSet<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return HashSet::new();
    };
    entries
        .flatten()
        .map(|entry| key(Path::new(&entry.file_name())))
        .collect()
}

pub(super) struct Stream {
    pub dirs: HashMap<PathBuf, Directory>,
    events: Receiver<Vec<Event>>,
    // Dropping this sender stops the run loop.
    _stop: Sender<()>,
}

/// FSEvents uses resolved paths and can spell the same name with a
/// different Unicode normalization from the one returned by Git.
pub(super) fn key(path: &Path) -> PathBuf {
    path.to_str()
        .map_or_else(|| path.to_owned(), |s| s.nfc().collect::<String>().into())
}

impl Stream {
    pub fn start(
        roots: Vec<PathBuf>,
        git: Option<PathBuf>,
        wake: Option<Waker>,
    ) -> Result<Self, String> {
        let (tx, events) = channel();
        let (stop, stopped) = channel();
        let (ready, started) = channel();
        std::thread::Builder::new()
            .name("noel-lsp-watch".into())
            .spawn(move || {
                let sink = Sink::default();
                let Ok(stream) = create(&roots, &sink) else {
                    let _ = ready.send(false);
                    return;
                };
                // SAFETY: the stream is scheduled, run and released on this
                // thread. Its callback can only run here while sink is live.
                unsafe {
                    FSEventStreamScheduleWithRunLoop(
                        stream,
                        CFRunLoopGetCurrent(),
                        kCFRunLoopDefaultMode,
                    );
                    let running = FSEventStreamStart(stream) != 0;
                    let _ = ready.send(running);
                    if running {
                        while matches!(
                            stopped.try_recv(),
                            Err(std::sync::mpsc::TryRecvError::Empty)
                        ) {
                            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, 1);
                            let mut events = sink.take();
                            if events.is_empty() {
                                continue;
                            }
                            prepare(&mut events, git.as_deref());
                            if tx.send(events).is_err() {
                                break;
                            }
                            if let Some(wake) = &wake {
                                wake();
                            }
                        }
                        FSEventStreamStop(stream);
                    }
                    FSEventStreamInvalidate(stream);
                    FSEventStreamRelease(stream);
                }
            })
            .map_err(|e| e.to_string())?;
        if started.recv() != Ok(true) {
            return Err("Could not start FSEvents".into());
        }
        Ok(Self {
            dirs: HashMap::new(),
            events,
            _stop: stop,
        })
    }

    pub fn add(&mut self, dir: &Path) -> Result<(), String> {
        self.insert(&crate::files::truename(dir), dir.to_owned(), names(dir))
    }

    fn insert(&mut self, raw: &Path, path: PathBuf, names: HashSet<PathBuf>) -> Result<(), String> {
        let name = key(raw);
        if self.dirs.len() >= super::MAX_WATCHES && !self.dirs.contains_key(&name) {
            return Err(super::limit_message());
        }
        self.dirs.entry(name).or_insert(Directory { path, names });
        Ok(())
    }

    pub fn drain(
        &mut self,
        sid: ServerId,
        id: &str,
        changes: &mut Vec<Change>,
    ) -> Result<(), String> {
        while let Ok(batch) = self.events.try_recv() {
            for event in batch {
                let raw = &event.path;
                let Some(parent) = raw.parent().and_then(|p| self.dirs.get_mut(&key(p))) else {
                    continue;
                };
                let Some(name) = raw.file_name() else {
                    continue;
                };
                let Some(typ) = parent.change(Path::new(name), &event) else {
                    continue;
                };
                let path = parent.path.join(name);
                if event.is_dir && typ == 3 {
                    let prefix = key(raw);
                    self.dirs.retain(|dir, _| !dir.starts_with(&prefix));
                }
                if event.is_dir && typ == 1 {
                    // Only snapshot names at registration. A child created
                    // right after a move may already be on disk by now.
                    self.insert(raw, path.clone(), HashSet::new())?;
                    for dir in event.descendants {
                        if let Ok(sub) = dir.strip_prefix(raw) {
                            self.insert(&dir, path.join(sub), HashSet::new())?;
                        }
                    }
                }
                // A create and a write can arrive together. A registration
                // asking only for writes still needs the second event.
                for typ in [Some(typ), (typ == 1 && event.modified).then_some(2)]
                    .into_iter()
                    .flatten()
                {
                    changes.push(Change {
                        path: path.clone(),
                        typ,
                        regs: vec![(sid, id.to_owned())],
                    });
                }
            }
        }
        Ok(())
    }
}

// fsevent-sys exposes the unbounded CFRunLoopRun. A bounded run lets the
// owning thread stop itself without sharing the run loop across threads.
unsafe extern "C" {
    fn CFRunLoopRunInMode(
        mode: CFStringRef,
        seconds: CFTimeInterval,
        return_after_source: Boolean,
    ) -> i32;
}

/// The callback just copies a batch. Resolve ambiguous names, discover
/// moved directories and ask Git on the run loop thread, outside the
/// callback and off the editor thread.
type Sink = RefCell<Vec<Event>>;

#[derive(Default)]
struct Event {
    path: PathBuf,
    created: bool,
    removed: bool,
    renamed: bool,
    modified: bool,
    is_dir: bool,
    gone: bool,
    descendants: Vec<PathBuf>,
}

fn prepare(events: &mut Vec<Event>, git: Option<&Path>) {
    let mut listings = HashMap::new();
    for e in events.iter_mut() {
        e.gone = if (e.renamed || (e.created && e.removed))
            && let (Some(parent), Some(name)) = (e.path.parent(), e.path.file_name())
        {
            !listings
                .entry(parent.to_owned())
                .or_insert_with(|| names(parent))
                .contains(&key(Path::new(name)))
        } else {
            e.removed
        };
    }
    let dirs = events
        .iter()
        .filter(|e| !e.gone && (e.created || e.renamed) && e.is_dir)
        .map(|e| &e.path);
    let ignored = ignored_dirs(git, dirs);
    events.retain(|e| !ignored.contains(&e.path));
    for e in events.iter_mut() {
        if !e.gone && e.is_dir && e.renamed {
            // FSEvents reports a move of the tree only at its root.
            e.descendants = super::walk_dirs(&e.path).into_iter().skip(1).collect();
        }
    }
    let ignored = ignored_dirs(git, events.iter().flat_map(|e| &e.descendants));
    for e in events {
        e.descendants.retain(|p| !ignored.contains(p));
    }
}

/// Only project directories are subject to Git's ignores. Check a batch
/// together, including empty directories and names containing newlines.
fn ignored_dirs<'a>(
    git: Option<&Path>,
    dirs: impl Iterator<Item = &'a PathBuf>,
) -> HashSet<PathBuf> {
    let mut ignored = HashSet::new();
    let Some(root) = git else { return ignored };
    let mut input = Vec::new();
    for dir in dirs {
        if let Ok(rel) = dir.strip_prefix(root)
            && !rel.as_os_str().is_empty()
        {
            if rel.starts_with(".git") {
                ignored.insert(dir.clone());
                continue;
            }
            input.extend_from_slice(b"./");
            input.extend_from_slice(rel.as_os_str().as_bytes());
            input.extend_from_slice(b"/\0");
        }
    }
    if input.is_empty() {
        return ignored;
    }
    let Ok(mut child) = Command::new("git")
        .args(["check-ignore", "--stdin", "-z"])
        .current_dir(root)
        .env_remove("GIT_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return ignored;
    };
    // A large batch can fill either pipe.
    let mut stdin = child.stdin.take().unwrap();
    let output = std::thread::scope(|s| {
        s.spawn(move || {
            let _ = stdin.write_all(&input);
        });
        child.wait_with_output()
    });
    if let Ok(out) = output {
        for name in out.stdout.split(|b| *b == 0).filter(|n| !n.is_empty()) {
            ignored.insert(root.join(std::ffi::OsStr::from_bytes(name)));
        }
    }
    ignored
}

fn create(roots: &[PathBuf], sink: &Sink) -> Result<FSEventStreamRef, ()> {
    let roots: Vec<_> = roots
        .iter()
        .map(|p| CString::new(p.as_os_str().as_bytes()))
        .collect::<Result<_, _>>()
        .map_err(|_| ())?;
    let context = FSEventStreamContext {
        version: 0,
        info: std::ptr::from_ref(sink).cast_mut().cast(),
        retain: None,
        release: None,
        copy_description: None,
    };
    // SAFETY: the array retains its strings. FSEventStreamCreate copies
    // the context and retains the paths. The caller keeps sink alive.
    unsafe {
        let paths = CFArrayCreateMutable(NULL, 0, &kCFTypeArrayCallBacks);
        if paths.is_null() {
            return Err(());
        }
        for root in roots {
            let s = CFStringCreateWithCString(NULL, root.as_ptr(), kCFStringEncodingUTF8);
            if s.is_null() {
                CFRelease(paths);
                return Err(());
            }
            CFArrayAppendValue(paths, s);
            CFRelease(s);
        }
        let stream = FSEventStreamCreate(
            NULL,
            callback,
            &context,
            paths,
            kFSEventStreamEventIdSinceNow,
            0.05,
            kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagNoDefer,
        );
        CFRelease(paths);
        if stream.is_null() {
            Err(())
        } else {
            Ok(stream)
        }
    }
}

extern "C" fn callback(
    _: FSEventStreamRef,
    info: *mut c_void,
    count: usize,
    paths: *mut c_void,
    flags: *const u32,
    _: *const u64,
) {
    // SAFETY: info borrows the run loop's Sink. Without UseCFTypes the
    // stream supplies count C strings and the same number of flags.
    let sink = unsafe { &*info.cast::<Sink>() };
    let mut batch = sink.borrow_mut();
    for i in 0..count {
        let (path, flag) = unsafe {
            (
                CStr::from_ptr(*paths.cast::<*const c_char>().add(i)),
                *flags.add(i),
            )
        };
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(path.to_bytes()));
        batch.push(Event {
            path,
            created: flag & kFSEventStreamEventFlagItemCreated != 0,
            removed: flag & kFSEventStreamEventFlagItemRemoved != 0,
            renamed: flag & kFSEventStreamEventFlagItemRenamed != 0,
            modified: flag & kFSEventStreamEventFlagItemModified != 0,
            is_dir: flag & kFSEventStreamEventFlagItemIsDir != 0,
            ..Event::default()
        });
    }
}
