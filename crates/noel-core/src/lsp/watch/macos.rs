//! One FSEvents stream per registration. A stream covers whole trees.
//! Only directories selected by the project (and newly created ones)
//! are of interest, and the server knows them by their original names.

use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use fsevent_sys::core_foundation::*;
use fsevent_sys::*;
use noel_lsp::transport::Waker;
use unicode_normalization::UnicodeNormalization;

use super::{Change, ServerId};

pub(super) struct Stream {
    pub dirs: HashMap<PathBuf, PathBuf>,
    events: Receiver<(PathBuf, u32)>,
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
    pub fn start(roots: Vec<PathBuf>, wake: Option<Waker>) -> Result<Self, String> {
        let (tx, events) = channel();
        let (stop, stopped) = channel();
        let (ready, started) = channel();
        std::thread::Builder::new()
            .name("noel-lsp-watch".into())
            .spawn(move || {
                let sink = Sink { tx, wake };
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
                            CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, 0);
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
        let name = key(&crate::files::truename(dir));
        if self.dirs.len() >= super::MAX_WATCHES && !self.dirs.contains_key(&name) {
            return Err(super::limit_message());
        }
        self.dirs.insert(name, dir.to_owned());
        Ok(())
    }

    pub fn drain(
        &mut self,
        sid: ServerId,
        id: &str,
        changes: &mut Vec<Change>,
    ) -> Result<(), String> {
        while let Ok((path, flags)) = self.events.try_recv() {
            let Some(parent) = path.parent().and_then(|p| self.dirs.get(&key(p))) else {
                continue;
            };
            let Some(name) = path.file_name() else {
                continue;
            };
            let path = parent.join(name);
            let is_dir = flags & kFSEventStreamEventFlagItemIsDir != 0;
            // The two ends of a rename arrive separately. Coalesced
            // events may also have both the create and remove flags.
            let created = flags & kFSEventStreamEventFlagItemCreated != 0;
            let removed = flags & kFSEventStreamEventFlagItemRemoved != 0;
            let typ = if flags & kFSEventStreamEventFlagItemRenamed != 0 || (created && removed) {
                if path.symlink_metadata().is_ok() {
                    1
                } else {
                    3
                }
            } else if removed {
                3
            } else if created {
                1
            } else if flags & kFSEventStreamEventFlagItemModified != 0 {
                2
            } else {
                continue;
            };
            if is_dir && typ == 3 {
                self.dirs.retain(|_, dir| !dir.starts_with(&path));
            }
            // A file created inside a new directory can be part of
            // this same batch. Register the parent before reading on.
            if is_dir && typ == 1 {
                self.add(&path)?;
            }
            // A create and a write can arrive together. A registration
            // asking only for writes still needs the second event.
            let modified = typ == 1 && flags & kFSEventStreamEventFlagItemModified != 0;
            for typ in [Some(typ), modified.then_some(2)].into_iter().flatten() {
                changes.push(Change {
                    path: path.clone(),
                    typ,
                    regs: vec![(sid, id.to_owned())],
                });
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

struct Sink {
    tx: Sender<(PathBuf, u32)>,
    wake: Option<Waker>,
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
    for i in 0..count {
        let (path, flag) = unsafe {
            (
                CStr::from_ptr(*paths.cast::<*const c_char>().add(i)),
                *flags.add(i),
            )
        };
        let path = PathBuf::from(std::ffi::OsStr::from_bytes(path.to_bytes()));
        if sink.tx.send((path, flag)).is_err() {
            return;
        }
    }
    if let Some(wake) = &sink.wake {
        wake();
    }
}
