//! `global-auto-revert-mode`, as Emacs's autorevert.el has it for file
//! buffers: a buffer that isn't modified is reread when its file changes
//! on disk. noel looks at the files every `auto-revert-interval` seconds,
//! and at a buffer's when it is switched to or the terminal is focused
//! (design §17.4), where Emacs is told by file notifications.

use std::time::{Duration, Instant};

use crate::buffer::BufferId;
use crate::cmd;
use crate::command::{CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::settings::{SettingId, Value, s};

pub fn commands() -> Vec<CommandSpec> {
    vec![cmd!(
        "global-auto-revert-mode",
        global_auto_revert_mode,
        CmdFlags::NONE,
        "&optional ARG",
        "Toggle Global Auto-Revert Mode.\nWhen on, a file-visiting buffer that isn't modified is reverted when its\nfile changes on disk, keeping point and windows at the end of the\nbuffer there. With a prefix argument, on if it is positive."
    )]
}

/// `global-auto-revert-mode`: toggles, or with a prefix argument turns on
/// if positive. Turned on, it reverts the buffers already stale; a
/// message of that is shown rather than the mode's own.
pub fn global_auto_revert_mode(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let on = match arg {
        PrefixArg::None => !ed.get::<s::GlobalAutoRevertMode>(),
        _ => arg.count() > 0,
    };
    ed.set_setting(SettingId::GlobalAutoRevertMode, Value::Bool(on));
    let state = if on { "enabled" } else { "disabled" };
    let said = on && auto_revert_buffers(ed) && ed.get::<s::AutoRevertVerbose>();
    if !said {
        ed.message(format!("Global Auto-Revert mode {state}"));
    }
    Ok(())
}

/// `auto-revert-buffers`: each stale file buffer reread. Whether any was.
pub fn auto_revert_buffers(ed: &mut Editor) -> bool {
    let interval = ed.get::<s::AutoRevertInterval>().max(1) as u64;
    ed.clock.next_auto_revert = Instant::now() + Duration::from_secs(interval);
    let buffers: Vec<BufferId> = ed.buffer_list.clone();
    let mut any = false;
    for b in buffers {
        any |= auto_revert_buffer(ed, b);
    }
    any
}

/// `auto-revert-handler` for buffer `b`: rereads it if it visits a file
/// that is readable and changed on disk, and it isn't modified
/// (`buffer-stale--default-function`), as a new file's buffer is once
/// the file appears. Point at the end of the buffer stays there, and so
/// do the windows' points at its end. Whether it was reread.
pub fn auto_revert_buffer(ed: &mut Editor, b: BufferId) -> bool {
    let Some(buf) = ed.buffers.get(b) else {
        return false;
    };
    let Some(path) = buf.file.as_ref().map(|f| f.path.clone()) else {
        return false;
    };
    if buf.is_modified()
        || !crate::files::changed_on_disk(ed, b)
        || std::fs::File::open(&path).is_err()
    {
        return false;
    }
    if ed.get::<s::AutoRevertVerbose>() {
        ed.message(format!("Reverting buffer ‘{}’", ed.buf(b).name));
    }
    let len = ed.buf(b).len();
    let eob = ed.buf(b).point() == len;
    let eob_windows: Vec<_> = ed
        .windows_showing(b)
        .into_iter()
        .filter(|&w| ed.window_point(w) == len)
        .collect();
    // Errors are ignored, as `ignore-errors` has it, and the buffer stays
    // as read-only as it was, as `C-x C-q` may have made it.
    let read_only = ed.buf(b).text.is_read_only();
    let _ = crate::files::revert_buffer_from_file(ed, b);
    ed.buf_mut(b).text.set_read_only(read_only);
    let len = ed.buf(b).len();
    if eob {
        ed.buf_mut(b).text.set_point(len);
    }
    for w in eob_windows {
        ed.set_window_point(w, len);
    }
    ed.needs_redisplay = true;
    true
}

#[cfg(test)]
mod tests {
    use crate::testing::Harness;

    // The batch oracle can't see these: auto-revert yields to the keys
    // still to come there (`auto-revert-stop-on-user-input`), a buffer not
    // shown isn't recorded, and Emacs rereads on file notifications that
    // batch doesn't wait for.

    fn text_of(h: &Harness, name: &str) -> String {
        h.ed.buf(h.ed.find_buffer(name).unwrap()).contents()
    }

    #[test]
    fn the_timer_rereads_every_changed_buffer_not_modified() {
        let mut h = Harness::new().file("t.txt", "abc\n");
        let dir = h.dir.path().to_path_buf();
        std::fs::write(dir.join("u.txt"), "old\n").unwrap();
        std::fs::write(dir.join("v.txt"), "keep\n").unwrap();
        h.type_keys("C-x C-f u.txt RET C-x C-f v.txt RET x C-x b t.txt RET M->");
        h.type_keys("M-x global-auto-revert-mode RET");
        assert_eq!(
            h.message().as_deref(),
            Some("Global Auto-Revert mode enabled")
        );
        std::fs::write(dir.join("t.txt"), "abc\nmore\n").unwrap();
        std::fs::write(dir.join("u.txt"), "newer\n").unwrap();
        std::fs::write(dir.join("v.txt"), "changed\n").unwrap();
        h.ed.clock.next_auto_revert = std::time::Instant::now();
        h.ed.run_timers();
        assert_eq!(text_of(&h, "u.txt"), "newer\n");
        // Point at the end stays there.
        assert_eq!(h.text(), "abc\nmore\n");
        assert_eq!(h.point(), h.text().len());
        // A modified buffer is left as it is.
        assert_eq!(text_of(&h, "v.txt"), "xkeep\n");
        // The next check is an interval away.
        assert!(h.ed.clock.next_auto_revert > std::time::Instant::now());
    }

    #[test]
    fn undo_brings_back_the_text_before_the_revert() {
        // As the oracle Emacs has it once auto-revert gets to the buffer.
        let mut h = Harness::new().file("t.txt", "abc\n");
        h.type_keys("x C-x C-s M-x global-auto-revert-mode RET");
        std::fs::write(h.dir.path().join("t.txt"), "hello world").unwrap();
        h.ed.clock.next_auto_revert = std::time::Instant::now();
        h.ed.run_timers();
        assert_eq!(h.text(), "hello world");
        assert!(!h.ed.cur().is_modified());
        h.type_keys("C-/");
        assert_eq!(h.text(), "xabc\n");
        assert_eq!(h.point(), 0);
        // Modified, as the revert's record of its first change has the
        // file as it was saved, not as it now is.
        assert!(h.ed.cur().is_modified());
    }

    #[test]
    fn rereading_keeps_the_buffer_as_read_only_as_it_was() {
        // autorevert.el binds buffer-read-only around the revert.
        use std::os::unix::fs::PermissionsExt;
        let mut h = Harness::new().file("t.txt", "abc\n");
        let path = h.dir.path().join("t.txt");
        h.type_keys("M-x global-auto-revert-mode RET");
        std::fs::write(&path, "newer\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
        h.ed.clock.next_auto_revert = std::time::Instant::now();
        h.ed.run_timers();
        assert_eq!(h.text(), "newer\n");
        assert!(!h.ed.cur().is_read_only());
        // Made read-only by hand, it stays so.
        h.type_keys("C-x C-q");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::fs::write(&path, "newest\n").unwrap();
        h.ed.clock.next_auto_revert = std::time::Instant::now();
        h.ed.run_timers();
        assert_eq!(h.text(), "newest\n");
        assert!(h.ed.cur().is_read_only());
    }

    #[test]
    fn switching_to_a_changed_buffer_rereads_it() {
        let mut h = Harness::new().file("t.txt", "abc\n");
        let dir = h.dir.path().to_path_buf();
        std::fs::write(dir.join("u.txt"), "old\n").unwrap();
        h.type_keys("C-x C-f u.txt RET C-x b RET M-x global-auto-revert-mode RET");
        std::fs::write(dir.join("u.txt"), "newer\n").unwrap();
        h.type_keys("C-x b RET");
        assert_eq!(h.text(), "newer\n");
        assert_eq!(h.message().as_deref(), Some("Reverting buffer ‘u.txt’"));
        // Off, it is only pointed out, as before (design §17.4).
        h.type_keys("M-x global-auto-revert-mode RET C-x b RET");
        std::fs::write(dir.join("u.txt"), "newest\n").unwrap();
        h.type_keys("C-x b RET");
        assert_eq!(h.text(), "newer\n");
        assert_eq!(
            h.message().as_deref(),
            Some("u.txt changed on disk; M-x revert-buffer to reload")
        );
    }
}
