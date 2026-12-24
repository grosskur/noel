//! Read a local directory without spawning ls. The rendered text is also
//! searchable when details are hidden: only the display skips those columns.
use std::collections::HashMap;
use std::ffi::{CStr, CString, OsStr, OsString};
use std::fmt::Write;
use std::fs::{self, Metadata};
use std::ops::Range;
use std::os::unix::{
    ffi::OsStrExt,
    fs::{FileTypeExt, MetadataExt},
};
use std::path::{Path, PathBuf};

use crate::buffer::{BufferId, FaceList, MarkupDisplays};
use crate::command::{CmdError, CmdResult};
use crate::editor::Editor;
use smallvec::smallvec;

#[derive(Clone, Copy, Default, PartialEq)]
enum Sort {
    #[default]
    Name,
    Date,
    Size,
}

#[derive(Clone, Copy)]
pub(crate) struct Options {
    all: bool,
    almost_all: bool,
    sort: Sort,
    reverse: bool,
    human: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            all: true,
            almost_all: false,
            sort: Sort::Name,
            reverse: false,
            human: false,
        }
    }
}

impl Options {
    pub(super) fn parse(s: &str) -> Result<Self, CmdError> {
        let mut opts = Self {
            all: false,
            ..Self::default()
        };
        for c in s.chars() {
            match c {
                'a' => opts.all = true,
                'A' => opts.almost_all = true,
                't' => opts.sort = Sort::Date,
                'S' => opts.sort = Sort::Size,
                'r' => opts.reverse = true,
                'h' => opts.human = true,
                '-' | 'l' | ' ' => (),
                _ => return Err(CmdError::user(format!("Unsupported Dired switch: {c}"))),
            }
        }
        Ok(opts)
    }
    pub(super) fn switches(self) -> String {
        let mut s = String::from("-");
        if self.all {
            s.push('a')
        } else if self.almost_all {
            s.push('A')
        }
        s.push('l');
        match self.sort {
            Sort::Date => s.push('t'),
            Sort::Size => s.push('S'),
            _ => (),
        }
        if self.reverse {
            s.push('r')
        }
        if self.human {
            s.push('h')
        }
        s
    }
    pub(super) fn toggle(&mut self) {
        self.sort = if self.sort == Sort::Date {
            Sort::Name
        } else {
            Sort::Date
        };
    }
}

#[derive(Clone)]
pub(super) struct Row {
    pub name: OsString,
    pub meta: Metadata,
    pub mark: char,
    pub start: usize,
    pub filename: Range<usize>,
    link: Option<PathBuf>,
    details: String,
}

impl Row {
    fn read(dir: &Path, name: OsString) -> Result<Option<Self>, CmdError> {
        let path = dir.join(&name);
        let meta = match path.symlink_metadata() {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let link = if meta.is_symlink() {
            fs::read_link(&path).ok()
        } else {
            None
        };
        Ok(Some(Self {
            name,
            meta,
            mark: ' ',
            start: 0,
            filename: 0..0,
            link,
            details: String::new(),
        }))
    }

    pub fn dot(&self) -> bool {
        self.name == "." || self.name == ".."
    }
    fn face(&self) -> Option<&'static str> {
        match self.mark {
            'D' => Some("dired-flagged"),
            '*' => Some("dired-marked"),
            _ if self.meta.is_symlink() => Some("dired-symlink"),
            _ if self.meta.is_dir() => Some("dired-directory"),
            _ => None,
        }
    }
    fn props(&self) -> impl Iterator<Item = (Range<usize>, FaceList)> {
        let mut props = smallvec::SmallVec::<[_; 3]>::new();
        if self.mark != ' ' {
            props.push((
                self.start..self.start + 1,
                smallvec![if self.mark == 'D' {
                    "dired-flagged"
                } else {
                    "dired-mark"
                }],
            ));
        }
        if !self.meta.is_dir() && self.meta.mode() & 0o020 != 0 {
            props.push((
                self.start + 7..self.start + 8,
                smallvec!["dired-perm-write"],
            ));
        }
        if let Some(face) = self.face() {
            props.push((self.filename.clone(), smallvec![face]));
        }
        props.into_iter()
    }
}

#[derive(Clone)]
pub(crate) struct Listing {
    pub(super) dir: PathBuf,
    pub(super) options: Options,
    pub(super) rows: Vec<Row>,
    pub(super) tick: u64,
    pub(super) hidden: bool,
    header: String,
    len: usize,
    details: MarkupDisplays,
}

impl Listing {
    pub(crate) fn mode_name(&self) -> &'static str {
        match self.options.sort {
            Sort::Name => "Dired by name",
            Sort::Date => "Dired by date",
            Sort::Size => "Dired by size",
        }
    }

    pub(crate) fn displays(&self, tick: u64) -> Option<MarkupDisplays> {
        (self.hidden && self.tick == tick).then(|| self.details.clone())
    }

    pub(super) fn read(ed: &mut Editor, dir: &Path, options: Options) -> Result<Self, CmdError> {
        let dir = dir.to_owned();
        let batch = ed.options.batch_display;
        crate::worker::run(ed, move |cancel| {
            let mut rows = Vec::new();
            let mut add = |name: OsString| -> CmdResult {
                cancel.check()?;
                if let Some(row) = Row::read(&dir, name)? {
                    rows.push(row);
                }
                Ok(())
            };
            let entries = fs::read_dir(&dir)?;
            if options.all {
                add(".".into())?;
                add("..".into())?;
            }
            for entry in entries {
                let name = entry?.file_name();
                if options.all || options.almost_all || !name.as_bytes().starts_with(b".") {
                    add(name)?;
                }
            }
            rows.sort_unstable_by(|a, b| {
                let order = match options.sort {
                    Sort::Name => std::cmp::Ordering::Equal,
                    Sort::Date => (b.meta.mtime(), b.meta.mtime_nsec())
                        .cmp(&(a.meta.mtime(), a.meta.mtime_nsec())),
                    Sort::Size => b.meta.len().cmp(&a.meta.len()),
                }
                .then_with(|| a.name.cmp(&b.name));
                if options.reverse {
                    order.reverse()
                } else {
                    order
                }
            });
            cancel.check()?;
            details(&mut rows, options.human);
            let mut header = format!("  {}:", quoted(dir.as_os_str()));
            if !batch && let Some(available) = space(&dir) {
                write!(header, " ({available} available)").unwrap();
            }
            header.push('\n');
            Ok(Self {
                dir,
                options,
                rows,
                tick: 0,
                hidden: false,
                header,
                len: 0,
                details: Default::default(),
            })
        })
    }

    // Line zero is the header. The final newline has an empty line after it.
    pub(super) fn line(&self, pos: usize) -> usize {
        if pos >= self.len {
            self.rows.len() + 1
        } else {
            self.rows.partition_point(|r| r.start <= pos)
        }
    }
    pub(super) fn position(&self, line: usize) -> usize {
        if line == 0 {
            0
        } else {
            self.rows
                .get(line - 1)
                .map_or(self.len, |r| r.filename.start)
        }
    }
    pub(super) fn row(&self, pos: usize) -> Option<&Row> {
        self.rows.get(self.line(pos).checked_sub(1)?)
    }
    pub(super) fn render(&mut self) -> String {
        let mut text = self.header.clone();
        let mut details = Vec::new();
        for r in &mut self.rows {
            r.start = text.len();
            text.push(r.mark);
            text.push(' ');
            let start = text.len();
            text.push_str(&r.details);
            details.push((start..text.len(), Default::default()));
            let start = text.len();
            text.push_str(&quoted(&r.name));
            r.filename = start..text.len();
            if let Some(link) = &r.link {
                let start = text.len();
                text.push_str(" -> ");
                text.push_str(&quoted(link.as_os_str()));
                details.push((start..text.len(), Default::default()));
            }
            text.push('\n');
        }
        self.len = text.len();
        self.details = details.into();
        text
    }

    /// The `l` command updates only the selected rows. In particular it
    /// cannot restore lines omitted with `k` or discover new files.
    pub(super) fn redisplay(mut self, ed: &mut Editor, indices: Vec<usize>) -> CmdResult {
        let refreshed = crate::worker::run(ed, move |cancel| {
            let mut rows = Vec::with_capacity(self.rows.len());
            let mut selected = indices.into_iter().peekable();
            for (i, old) in self.rows.into_iter().enumerate() {
                cancel.check()?;
                if selected.next_if_eq(&i).is_some() {
                    if let Some(row) = Row::read(&self.dir, old.name)? {
                        rows.push(row);
                    }
                } else {
                    rows.push(old);
                }
            }
            details(&mut rows, self.options.human);
            self.rows = rows;
            Ok(self)
        })?;
        refreshed.install(ed, ed.current);
        Ok(())
    }

    /// Keep marks by name and file identity. A replacement that appeared
    /// between two reads must never inherit a pending deletion.
    pub(super) fn install(mut self, ed: &mut Editor, b: BufferId) {
        if let Some(old) = &ed.buf(b).dired {
            self.hidden = old.hidden;
            let marks: HashMap<_, _> = old
                .rows
                .iter()
                .filter(|r| r.mark != ' ')
                .map(|r| (&r.name, r))
                .collect();
            for r in &mut self.rows {
                if let Some(prev) = marks.get(&r.name)
                    && prev.meta.dev() == r.meta.dev()
                    && prev.meta.ino() == r.meta.ino()
                {
                    r.mark = prev.mark;
                }
            }
        }
        self.replace(ed, b);
    }

    /// Restore point and window starts by file name after sorting, deleting
    /// lines or changing the width of a column.
    pub(super) fn replace(mut self, ed: &mut Editor, b: BufferId) {
        let text = self.render();
        let old = ed.buf(b).dired.as_ref();
        let restore = |pos: usize, start: bool| {
            let Some(old) = old else {
                return if start {
                    0
                } else {
                    self.rows
                        .iter()
                        .find(|r| !r.dot())
                        .map_or(self.position(1), |r| r.filename.start)
                };
            };
            let line = old.line(pos);
            if line == 0 {
                return 0;
            }
            if line > old.rows.len() {
                return self.len;
            }
            let name = &old.rows[line - 1].name;
            let row = self
                .rows
                .iter()
                .find(|r| &r.name == name)
                .or_else(|| self.rows.get(line - 1));
            row.map_or(self.len, |r| if start { r.start } else { r.filename.start })
        };
        let point = restore(ed.buf(b).point(), false);
        let windows: Vec<_> = ed
            .windows_showing(b)
            .into_iter()
            .map(|w| {
                (
                    w,
                    restore(ed.window_point(w), false),
                    restore(ed.window_start(w), true),
                )
            })
            .collect();
        // A previously displayed Dired buffer also has markers in every
        // window's buffer history. They would otherwise collapse to zero.
        let mut history = Vec::new();
        let t = &ed.buf(b).text;
        for w in ed.tree.leaves() {
            for prev in &ed.win(w).prev_buffers {
                if prev.buffer == b {
                    history.push((prev.point, restore(t.marker_pos(prev.point), false)));
                    history.push((prev.start, restore(t.marker_pos(prev.start), true)));
                }
            }
        }
        let buf = ed.buf_mut(b);
        buf.default_directory = self.dir.clone();
        buf.set_contents(&text);
        buf.text.set_read_only(true);
        buf.text.set_undo_enabled(false);
        buf.text
            .set_modified(self.rows.iter().any(|r| r.mark != ' '));
        // The header face covers only the directory, up to the colon
        // before the optional free-space report. Names can contain colons.
        let end = self.header.rfind(':').expect("directory header separator");
        buf.props.push((2..end, smallvec!["dired-header"]));
        buf.props.extend(self.rows.iter().flat_map(Row::props));
        buf.text.set_point(point);
        for (m, p) in history {
            buf.text.set_marker(m, p);
        }
        self.tick = buf.text.tick();
        buf.dired = Some(self);
        for (w, p, start) in windows {
            ed.set_window_point(w, p);
            ed.set_window_start(w, start);
        }
    }

    /// Changing marks doesn't move any other character in the listing.
    pub(super) fn mark(ed: &mut Editor, changes: &[(usize, char)]) {
        let buf = ed.cur_mut();
        let mut d = buf.dired.take().unwrap();
        buf.with_writable(|t| {
            for &(i, c) in changes {
                let r = &mut d.rows[i];
                if r.mark != c {
                    r.mark = c;
                    t.replace(r.start..r.start + 1, &c.to_string())
                        .expect("writable listing");
                }
            }
            t.set_modified(d.rows.iter().any(|r| r.mark != ' '));
        });
        d.tick = buf.text.tick();
        buf.props.truncate(1);
        buf.props.extend(d.rows.iter().flat_map(Row::props));
        buf.dired = Some(d);
    }
}

/// Quote nonprinting characters, including invalid UTF-8, one row per name.
pub(super) fn quoted(s: &OsStr) -> String {
    let mut out = String::new();
    for chunk in s.as_bytes().utf8_chunks() {
        for c in chunk.valid().chars() {
            match c {
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                '\r' => out.push_str("\\r"),
                '\\' => out.push_str("\\\\"),
                c if c.is_control() => write!(out, "\\{:03o}", c as u32).unwrap(),
                c => out.push(c),
            }
        }
        for byte in chunk.invalid() {
            write!(out, "\\{byte:03o}").unwrap();
        }
    }
    out
}

fn permissions(meta: &Metadata) -> String {
    let t = meta.file_type();
    let mut s = String::from(if t.is_dir() {
        "d"
    } else if t.is_symlink() {
        "l"
    } else if t.is_socket() {
        "s"
    } else if t.is_fifo() {
        "p"
    } else if t.is_block_device() {
        "b"
    } else if t.is_char_device() {
        "c"
    } else {
        "-"
    });
    let m = meta.mode();
    for (shift, bit, letter) in [(6, 0o4000, 's'), (3, 0o2000, 's'), (0, 0o1000, 't')] {
        let bits = m >> shift;
        s.push(if bits & 4 != 0 { 'r' } else { '-' });
        s.push(if bits & 2 != 0 { 'w' } else { '-' });
        s.push(match (m & bit != 0, bits & 1 != 0) {
            (true, true) => letter,
            (true, false) => letter.to_ascii_uppercase(),
            (false, true) => 'x',
            _ => '-',
        });
    }
    s
}

fn date(time: i64, now: i64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let t = time as libc::time_t;
    let mut tm = std::mem::MaybeUninit::uninit();
    // SAFETY: localtime_r initializes the local tm on success.
    let tm = unsafe {
        if libc::localtime_r(&t, tm.as_mut_ptr()).is_null() {
            return "???  ? ??:??".into();
        }
        tm.assume_init()
    };
    let clock = if (0..15_778_476).contains(&now.saturating_sub(time)) {
        format!("{:02}:{:02}", tm.tm_hour, tm.tm_min)
    } else {
        format!("{:5}", tm.tm_year + 1900)
    };
    format!("{} {:>2} {clock}", MONTHS[tm.tm_mon as usize], tm.tm_mday)
}

fn owner(id: u32, group: bool) -> String {
    let mut buf = [0i8; 16384];
    // SAFETY: the reentrant lookups initialize their result and place the
    // name in buf. Copy it before either local goes out of scope.
    unsafe {
        let name = if group {
            let mut entry = std::mem::MaybeUninit::uninit();
            let mut result = std::ptr::null_mut();
            if libc::getgrgid_r(
                id,
                entry.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut result,
            ) != 0
                || result.is_null()
            {
                return id.to_string();
            }
            (*result).gr_name
        } else {
            let mut entry = std::mem::MaybeUninit::uninit();
            let mut result = std::ptr::null_mut();
            if libc::getpwuid_r(
                id,
                entry.as_mut_ptr(),
                buf.as_mut_ptr().cast(),
                buf.len(),
                &mut result,
            ) != 0
                || result.is_null()
            {
                return id.to_string();
            }
            (*result).pw_name
        };
        CStr::from_ptr(name).to_string_lossy().into_owned()
    }
}

pub(super) fn human(n: u64, space: bool) -> String {
    let mut x = n as f64;
    for unit in ["", "K", "M", "G", "T", "P", "E"] {
        if x < 1024.0 {
            if unit.is_empty() {
                return if space {
                    format!("{n} B")
                } else {
                    n.to_string()
                };
            }
            let value = if x < 10.0 {
                format!("{x:.1}")
            } else {
                format!("{x:.0}")
            };
            return if space {
                format!("{value} {unit}iB")
            } else {
                format!("{value}{unit}")
            };
        }
        x /= 1024.0;
    }
    n.to_string()
}

fn space(dir: &Path) -> Option<String> {
    let path = CString::new(dir.as_os_str().as_bytes()).ok()?;
    let mut out = std::mem::MaybeUninit::uninit();
    // SAFETY: path is NUL terminated and statvfs initializes out on success.
    let s = unsafe {
        if libc::statvfs(path.as_ptr(), out.as_mut_ptr()) != 0 {
            return None;
        }
        out.assume_init()
    };
    #[allow(clippy::unnecessary_cast)]
    Some(human(
        (s.f_bavail as u64).saturating_mul(s.f_frsize as u64),
        true,
    ))
}

fn details(rows: &mut [Row], abbreviate: bool) {
    let mut users = HashMap::new();
    let mut groups = HashMap::new();
    let mut links = 1;
    let mut size = 1;
    for r in &mut *rows {
        let m = &r.meta;
        users
            .entry(m.uid())
            .or_insert_with(|| owner(m.uid(), false));
        groups
            .entry(m.gid())
            .or_insert_with(|| owner(m.gid(), true));
        links = links.max(m.nlink().to_string().len());
        r.details = if abbreviate {
            human(m.len(), false)
        } else {
            m.len().to_string()
        };
        size = size.max(r.details.len());
    }
    let user = users.values().map(String::len).max().unwrap_or(0);
    let group = groups.values().map(String::len).max().unwrap_or(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    for r in rows {
        let m = &r.meta;
        r.details = format!(
            "{} {:>links$} {:user$} {:group$} {:>size$} {} ",
            permissions(m),
            m.nlink(),
            users[&m.uid()],
            groups[&m.gid()],
            r.details,
            date(m.mtime(), now)
        );
    }
}
