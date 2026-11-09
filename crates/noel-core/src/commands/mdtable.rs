//! markdown-ts-mode's tables (pipe tables).

use crate::command::{CmdResult, PrefixArg};
use crate::editor::Editor;

/// `markdown-ts-table-insert-table`.
pub fn markdown_ts_table_insert_table(_ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    Ok(())
}
