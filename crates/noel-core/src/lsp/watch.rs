//! Watched files (`workspace/didChangeWatchedFiles`), as eglot watches
//! them for a server that registers the capability (design §27): every
//! directory of the project's files is watched (inotify or FSEvents),
//! and a file created, changed or deleted there that one of the
//! registration's globs matches, and that no buffer the server manages
//! visits, is reported. A directory created is watched too. At most
//! `eglot-max-file-watches` (10000) directories are watched.

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::collections::HashMap;
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::sync::mpsc::{Receiver, Sender, channel};

use noel_lsp::Value;
#[cfg(any(target_os = "linux", target_os = "macos"))]
use noel_lsp::json;

#[cfg(any(target_os = "linux", target_os = "macos"))]
use crate::buffer::BufferId;
use crate::editor::Editor;

use super::ServerId;

/// `eglot-max-file-watches`.
const MAX_WATCHES: usize = 10_000;

/// Whether noel can watch files here.
pub const SUPPORTED: bool = cfg!(any(target_os = "linux", target_os = "macos"));

#[cfg(target_os = "macos")]
mod macos;

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn limit_message() -> String {
    format!(
        "Reached ‘eglot-max-file-watches’ limit of {MAX_WATCHES}, not watching some directories"
    )
}

/// A glob, as eglot's glob compiler reads LSP's: `**` (with the `/` after
/// it) for any directories, `*` and `?` within a name, `{a,b}`, `[a-z]`
/// and `[^a-z]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    Lit(String),
    Star,
    StarStar,
    Any,
    /// Alternatives, each a glob of its own (`eglot--glob-emit-{}`).
    Alt(Vec<Vec<Tok>>),
    Class(bool, Vec<(char, char)>),
}

pub fn parse_glob(g: &str) -> Vec<Tok> {
    let cs: Vec<char> = g.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let mut lit = String::new();
    let flush = |lit: &mut String, out: &mut Vec<Tok>| {
        if !lit.is_empty() {
            out.push(Tok::Lit(std::mem::take(lit)));
        }
    };
    while i < cs.len() {
        match cs[i] {
            '*' if cs.get(i + 1) == Some(&'*') => {
                flush(&mut lit, &mut out);
                i += 2;
                if cs.get(i) == Some(&'/') {
                    i += 1;
                }
                out.push(Tok::StarStar);
            }
            '*' => {
                flush(&mut lit, &mut out);
                out.push(Tok::Star);
                i += 1;
            }
            '?' => {
                flush(&mut lit, &mut out);
                out.push(Tok::Any);
                i += 1;
            }
            '{' if cs[i + 1..].contains(&'}') => {
                flush(&mut lit, &mut out);
                let end = i + 1 + cs[i + 1..].iter().position(|&c| c == '}').unwrap();
                let inner: String = cs[i + 1..end].iter().collect();
                out.push(Tok::Alt(inner.split(',').map(parse_glob).collect()));
                i = end + 1;
            }
            '[' if cs[i + 1..].contains(&']') => {
                flush(&mut lit, &mut out);
                let end = i + 1 + cs[i + 1..].iter().position(|&c| c == ']').unwrap();
                let mut body = &cs[i + 1..end];
                let neg = body.first() == Some(&'^') || body.first() == Some(&'!');
                if neg {
                    body = &body[1..];
                }
                let mut ranges = Vec::new();
                let mut k = 0;
                while k < body.len() {
                    if k + 2 < body.len() && body[k + 1] == '-' {
                        ranges.push((body[k], body[k + 2]));
                        k += 3;
                    } else {
                        ranges.push((body[k], body[k]));
                        k += 1;
                    }
                }
                out.push(Tok::Class(neg, ranges));
                i = end + 1;
            }
            c => {
                lit.push(c);
                i += 1;
            }
        }
    }
    flush(&mut lit, &mut out);
    out
}

/// Whether `s` matches the glob `toks`, all of it.
pub fn glob_match(toks: &[Tok], s: &str) -> bool {
    fn go(toks: &[Tok], s: &[char]) -> bool {
        let Some((t, rest)) = toks.split_first() else {
            return s.is_empty();
        };
        match t {
            Tok::Lit(l) => {
                let l: Vec<char> = l.chars().collect();
                s.starts_with(&l) && go(rest, &s[l.len()..])
            }
            Tok::Any => s.first().is_some_and(|&c| c != '/') && go(rest, &s[1..]),
            Tok::Star => {
                let mut i = 0;
                loop {
                    if go(rest, &s[i..]) {
                        return true;
                    }
                    if i >= s.len() || s[i] == '/' {
                        return false;
                    }
                    i += 1;
                }
            }
            Tok::StarStar if rest.is_empty() => true,
            Tok::StarStar => {
                (0..=s.len()).any(|i| (i == 0 || s[i - 1] == '/') && go(rest, &s[i..]))
            }
            Tok::Alt(alts) => alts.iter().any(|a| {
                let mut t = a.clone();
                t.extend_from_slice(rest);
                go(&t, s)
            }),
            Tok::Class(neg, ranges) => match s.first() {
                Some(&c) if c != '/' => {
                    let hit = ranges.iter().any(|&(a, b)| a <= c && c <= b);
                    hit != *neg && go(rest, &s[1..])
                }
                _ => false,
            },
        }
    }
    let cs: Vec<char> = s.chars().collect();
    go(toks, &cs)
}

/// Globs, each with the kinds of change it wants (create 1, change 2,
/// delete 4), and the directory they are relative to, if any.
type Group = (Option<PathBuf>, Vec<(Vec<Tok>, u8)>);

/// One registration: its globs, grouped by their base directory.
struct Registration {
    server: ServerId,
    id: String,
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    groups: Vec<Group>,
    #[cfg(target_os = "macos")]
    stream: macos::Stream,
}

/// What the inotify thread reads.
#[cfg(target_os = "linux")]
struct Raw {
    wd: i32,
    mask: u32,
    name: std::ffi::OsString,
}

/// The editor's watches.
#[cfg_attr(not(target_os = "linux"), derive(Default))]
pub struct Watches {
    #[cfg(target_os = "linux")]
    fd: Option<i32>,
    registrations: Vec<Registration>,
    /// Each watch descriptor's directory, and the registrations (by
    /// server and id) watching it.
    #[cfg(target_os = "linux")]
    dirs: HashMap<i32, (PathBuf, Vec<(ServerId, String)>)>,
    #[cfg(target_os = "linux")]
    tx: Sender<Raw>,
    #[cfg(target_os = "linux")]
    rx: Receiver<Raw>,
}

#[cfg(target_os = "linux")]
impl Default for Watches {
    fn default() -> Watches {
        let (tx, rx) = channel();
        Watches {
            fd: None,
            registrations: Vec::new(),
            dirs: HashMap::new(),
            tx,
            rx,
        }
    }
}

#[cfg(target_os = "linux")]
impl Drop for Watches {
    fn drop(&mut self) {
        if let Some(fd) = self.fd {
            // SAFETY: closing our own descriptor; the reader thread then
            // gets an error and ends.
            unsafe {
                libc::close(fd);
            }
        }
    }
}

#[cfg(target_os = "linux")]
const MASK: u32 = libc::IN_CREATE
    | libc::IN_DELETE
    | libc::IN_MODIFY
    | libc::IN_MOVED_FROM
    | libc::IN_MOVED_TO
    | libc::IN_ONLYDIR;

/// Starts the inotify reader, once.
#[cfg(target_os = "linux")]
fn start(ed: &mut Editor) -> Option<i32> {
    if let Some(fd) = ed.lsp.watches.fd {
        return Some(fd);
    }
    // SAFETY: plain system call.
    let fd = unsafe { libc::inotify_init1(libc::IN_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    let tx = ed.lsp.watches.tx.clone();
    let waker = ed.frontend.waker();
    std::thread::Builder::new()
        .name("noel-lsp-watch".into())
        .spawn(move || {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                // SAFETY: reading into our buffer from our descriptor.
                let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
                if n <= 0 {
                    break;
                }
                let n = n as usize;
                let mut at = 0;
                let head = std::mem::size_of::<libc::inotify_event>();
                while at + head <= n {
                    // SAFETY: the kernel wrote whole events; read one
                    // unaligned.
                    let ev: libc::inotify_event =
                        unsafe { std::ptr::read_unaligned(buf[at..].as_ptr().cast()) };
                    let len = ev.len as usize;
                    let name_bytes = &buf[at + head..(at + head + len).min(n)];
                    let end = name_bytes
                        .iter()
                        .position(|&b| b == 0)
                        .unwrap_or(name_bytes.len());
                    use std::os::unix::ffi::OsStrExt;
                    let name = std::ffi::OsStr::from_bytes(&name_bytes[..end]).to_os_string();
                    if tx
                        .send(Raw {
                            wd: ev.wd,
                            mask: ev.mask,
                            name,
                        })
                        .is_err()
                    {
                        return;
                    }
                    at += head + len;
                }
                if let Some(w) = &waker {
                    w();
                }
            }
        })
        .ok()?;
    ed.lsp.watches.fd = Some(fd);
    Some(fd)
}

/// Watches directory `dir` for registration `(sid, id)`.
fn add_watch(ed: &mut Editor, sid: ServerId, id: &str, dir: &Path) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        let Some(fd) = start(ed) else {
            return Ok(());
        };
        let w = &mut ed.lsp.watches;
        if w.dirs.len() >= MAX_WATCHES {
            return Err(limit_message());
        }
        use std::os::unix::ffi::OsStrExt;
        let Ok(c) = std::ffi::CString::new(dir.as_os_str().as_bytes()) else {
            return Ok(());
        };
        // SAFETY: plain system call on our descriptor.
        let wd = unsafe { libc::inotify_add_watch(fd, c.as_ptr(), MASK) };
        if wd >= 0 {
            let e = w
                .dirs
                .entry(wd)
                .or_insert_with(|| (dir.to_path_buf(), Vec::new()));
            // A directory moved within the tree keeps its descriptor, now
            // under its new name.
            e.0 = dir.to_path_buf();
            if !e.1.iter().any(|(s, i)| *s == sid && i == id) {
                e.1.push((sid, id.to_string()));
            }
        }
    }
    #[cfg(target_os = "macos")]
    if let Some(reg) = ed
        .lsp
        .watches
        .registrations
        .iter_mut()
        .find(|r| r.server == sid && r.id == id)
    {
        reg.stream.add(dir)?;
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    let _ = (ed, sid, id, dir);
    Ok(())
}

/// `eglot-register-capability` for `workspace/didChangeWatchedFiles`:
/// watches the directories of the project's files for the globs of
/// `watchers`, grouped by their base directory.
pub fn register(ed: &mut Editor, sid: ServerId, id: &str, watchers: &[Value]) {
    unregister(ed, sid, id);
    let Some(root) = ed.lsp.servers.get(&sid).map(|s| s.root.clone()) else {
        return;
    };
    let mut groups: Vec<Group> = Vec::new();
    for w in watchers {
        let (pat, base) = match &w["globPattern"] {
            Value::String(p) => (p.clone(), None),
            Value::Object(o) => {
                let pat = o
                    .get("pattern")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let base = match o.get("baseUri") {
                    Some(Value::String(u)) => noel_lsp::uri_to_path(u),
                    Some(Value::Object(b)) => b
                        .get("uri")
                        .and_then(Value::as_str)
                        .and_then(noel_lsp::uri_to_path),
                    _ => None,
                };
                (pat, base)
            }
            _ => continue,
        };
        let kind = w["kind"].as_u64().unwrap_or(7) as u8;
        let toks = parse_glob(&pat);
        match groups.iter_mut().find(|(b, _)| *b == base) {
            Some((_, g)) => g.push((toks, kind)),
            None => groups.push((base, vec![(toks, kind)])),
        }
    }
    let bases: Vec<Option<PathBuf>> = groups.iter().map(|(b, _)| b.clone()).collect();
    #[cfg(target_os = "macos")]
    let stream = {
        if bases.is_empty() {
            return;
        }
        let mut roots: Vec<_> = bases
            .iter()
            .map(|b| crate::files::truename(b.as_ref().unwrap_or(&root)))
            .collect();
        roots.sort();
        roots.dedup();
        let git = (crate::commands::project::git_root(&root).as_ref() == Some(&root))
            .then(|| crate::files::truename(&root));
        match macos::Stream::start(roots, git, ed.frontend.waker()) {
            Ok(stream) => stream,
            Err(e) => {
                super::warn(ed, e);
                return;
            }
        }
    };
    ed.lsp.watches.registrations.push(Registration {
        #[cfg(target_os = "macos")]
        stream,
        server: sid,
        id: id.to_string(),
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        groups,
    });
    for base in bases {
        let dir = base.clone().unwrap_or_else(|| root.clone());
        let in_root = base.as_ref().is_none_or(|b| b.starts_with(&root));
        let mut dirs: Vec<PathBuf> = if in_root {
            // `subdirs-using-project`: the directories of the project's
            // files under it.
            let files = crate::commands::project::files_of(ed, &root).unwrap_or_default();
            let mut d: Vec<PathBuf> = files
                .iter()
                .filter_map(|f| f.parent().map(Path::to_path_buf))
                .filter(|p| p.starts_with(&dir))
                .collect();
            d.push(dir.clone());
            d
        } else {
            walk_dirs(&dir)
        };
        dirs.sort();
        dirs.dedup();
        for d in dirs {
            if let Err(e) = add_watch(ed, sid, id, &d) {
                super::warn(ed, e);
                unregister(ed, sid, id);
                return;
            }
        }
    }
}

/// Every directory under `dir`, as `find DIR -type d` lists them.
fn walk_dirs(dir: &Path) -> Vec<PathBuf> {
    let mut out = vec![dir.to_path_buf()];
    let mut i = 0;
    while i < out.len() && out.len() < MAX_WATCHES {
        if let Ok(rd) = std::fs::read_dir(&out[i]) {
            for e in rd.flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    out.push(e.path());
                }
            }
        }
        i += 1;
    }
    out
}

/// `eglot-unregister-capability`: the registration's watches go.
pub fn unregister(ed: &mut Editor, sid: ServerId, id: &str) {
    let w = &mut ed.lsp.watches;
    w.registrations.retain(|r| !(r.server == sid && r.id == id));
    #[cfg(target_os = "linux")]
    let fd = w.fd;
    #[cfg(target_os = "linux")]
    w.dirs.retain(|&wd, (_, regs)| {
        regs.retain(|(s, i)| !(*s == sid && i == id));
        let keep = !regs.is_empty();
        if !keep && let Some(fd) = fd {
            // SAFETY: plain system call on our descriptor.
            unsafe {
                libc::inotify_rm_watch(fd, wd);
            }
        }
        keep
    });
}

/// A server is gone: its registrations go.
pub fn server_gone(ed: &mut Editor, sid: ServerId) {
    let ids: Vec<String> = ed
        .lsp
        .watches
        .registrations
        .iter()
        .filter(|r| r.server == sid)
        .map(|r| r.id.clone())
        .collect();
    for id in ids {
        unregister(ed, sid, &id);
    }
}

/// How many directories are watched, for tests.
pub fn watched_dirs(ed: &Editor) -> usize {
    #[cfg(target_os = "linux")]
    {
        ed.lsp.watches.dirs.len()
    }
    #[cfg(target_os = "macos")]
    {
        ed.lsp
            .watches
            .registrations
            .iter()
            .flat_map(|r| r.stream.dirs.keys())
            .collect::<std::collections::HashSet<_>>()
            .len()
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = ed;
        0
    }
}

/// Whether a buffer server `sid` manages visits `path`.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn visited_by(ed: &Editor, sid: ServerId, path: &Path) -> bool {
    let Some(s) = ed.lsp.servers.get(&sid) else {
        return false;
    };
    #[cfg(target_os = "macos")]
    let resolved = macos::key(&crate::files::truename(path));
    s.managed.iter().any(|&b: &BufferId| {
        ed.buffers
            .get(b)
            .and_then(|x| x.file.as_ref())
            .is_some_and(|f| {
                #[cfg(target_os = "macos")]
                if macos::key(&f.truename) == resolved {
                    return true;
                }
                f.path == path
            })
    })
}

/// One native event in LSP terms (1 created, 2 changed, 3 deleted).
#[cfg(any(target_os = "linux", target_os = "macos"))]
struct Change {
    path: PathBuf,
    typ: u8,
    regs: Vec<(ServerId, String)>,
}

#[cfg(target_os = "linux")]
fn drain(ed: &mut Editor) -> Vec<Change> {
    let mut changes = Vec::new();
    while let Ok(e) = ed.lsp.watches.rx.try_recv() {
        // The directory is gone (or unwatched): so is its descriptor.
        if e.mask & libc::IN_IGNORED != 0 {
            ed.lsp.watches.dirs.remove(&e.wd);
            continue;
        }
        let Some((dir, regs)) = ed.lsp.watches.dirs.get(&e.wd).cloned() else {
            continue;
        };
        let (typ, is_dir) = {
            let t = if e.mask & (libc::IN_CREATE | libc::IN_MOVED_TO) != 0 {
                1
            } else if e.mask & libc::IN_MODIFY != 0 {
                2
            } else if e.mask & (libc::IN_DELETE | libc::IN_MOVED_FROM) != 0 {
                3
            } else {
                continue;
            };
            (t, e.mask & libc::IN_ISDIR != 0)
        };
        let path = dir.join(&e.name);
        if typ == 1 && is_dir {
            for (sid, id) in &regs {
                if let Err(e) = add_watch(ed, *sid, id, &path) {
                    super::warn(ed, e);
                    unregister(ed, *sid, id);
                }
            }
        }
        changes.push(Change { path, typ, regs });
    }
    changes
}

#[cfg(target_os = "macos")]
fn drain(ed: &mut Editor) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut errors = Vec::new();
    for reg in &mut ed.lsp.watches.registrations {
        if let Err(e) = reg.stream.drain(reg.server, &reg.id, &mut changes) {
            errors.push((reg.server, reg.id.clone(), e));
        }
    }
    for (sid, id, e) in errors {
        super::warn(ed, e);
        unregister(ed, sid, &id);
    }
    changes
}

/// Reports what the watches saw.
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn poll(ed: &mut Editor) {
    let mut out: HashMap<ServerId, Vec<Value>> = HashMap::new();
    for Change { path, typ, regs } in drain(ed) {
        let bit = 1u8 << (typ - 1);
        for (sid, id) in regs {
            if visited_by(ed, sid, &path) {
                continue;
            }
            let Some(reg) = ed
                .lsp
                .watches
                .registrations
                .iter()
                .find(|r| r.server == sid && r.id == id)
            else {
                continue;
            };
            let hit = reg.groups.iter().any(|(base, globs)| {
                let candidate = match base {
                    Some(b) => match path.strip_prefix(b) {
                        Ok(r) => r.to_string_lossy().into_owned(),
                        Err(_) => return false,
                    },
                    None => path.to_string_lossy().into_owned(),
                };
                globs
                    .iter()
                    .any(|(g, kind)| kind & bit != 0 && glob_match(g, &candidate))
            });
            if hit {
                let change = json!({"uri": noel_lsp::path_to_uri(&path), "type": typ});
                let v = out.entry(sid).or_default();
                if v.last() != Some(&change) {
                    v.push(change);
                }
            }
        }
    }
    for (sid, changes) in out {
        for c in changes {
            // eglot tells of each change as it comes.
            super::notify(
                ed,
                sid,
                "workspace/didChangeWatchedFiles",
                json!({"changes": [c]}),
            );
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn poll(_ed: &mut Editor) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        let g = |p: &str, s: &str| glob_match(&parse_glob(p), s);
        assert!(g("**/*.go", "/a/b/c.go"));
        assert!(g("**/*.go", "c.go"));
        assert!(!g("**/*.go", "c.goo"));
        assert!(g("*.{go,mod}", "go.mod"));
        assert!(!g("*.go", "a/b.go"));
        assert!(g("a?c", "abc"));
        assert!(!g("a?c", "a/c"));
        assert!(g("[a-c]x", "bx"));
        assert!(!g("[^a-c]x", "bx"));
        assert!(g("**/go.{mod,sum}", "/r/x/go.sum"));
        assert!(g("src/**", "src/a/b"));
        // Each alternative is a glob.
        assert!(g("**/{*.py,pyproject.toml}", "/r/x.py"));
        assert!(g("**/{*.py,pyproject.toml}", "/r/pyproject.toml"));
        assert!(!g("**/{*.py,pyproject.toml}", "/r/x.pyc"));
    }
}
