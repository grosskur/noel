//! Shell commands (design §18): `M-!`, `M-|` and `M-&`.

use std::process::ExitStatus;

use crate::buffer::BufferId;
use crate::editor::Editor;
use crate::process::Process;

/// Output of an `M-&` command, appended at its process mark.
pub fn async_filter(ed: &mut Editor, b: BufferId, mark: gmacs_text::MarkerId, text: &str) {
    crate::compile::insert_output(ed, b, mark, text);
}

/// The end of an `M-&` command.
pub fn async_sentinel(ed: &mut Editor, p: &Process, _status: ExitStatus) {
    let _ = (ed, p);
}
