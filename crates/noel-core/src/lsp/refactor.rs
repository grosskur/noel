//! Refactoring and formatting, as refactor.el and eglot do them (design
//! §27.8): `refactor-rename`, `refactor` and its kind commands, workspace
//! edits with `refactor-confirmation`, `eglot-format-buffer`,
//! `eglot-format`, formatting as you type, and formatting on save.

use std::path::{Path, PathBuf};
use std::time::Duration;

use noel_lsp::types::{self, DocumentChange, TextEdit, WorkspaceEdit};
use noel_lsp::{Value, json};
use noel_text::ColumnUnit;

use crate::buffer::BufferId;
use crate::cmd;
use crate::command::{CmdError, CmdFlags, CmdResult, CommandSpec, PrefixArg};
use crate::editor::Editor;
use crate::minibuffer::{HistKind, ReadOpts, Require};
use crate::settings::s;

pub fn commands() -> Vec<CommandSpec> {
    let mut v = vec![
        cmd!(
            "refactor-rename",
            rename,
            CmdFlags::CHANGES,
            "NEWNAME BACKEND",
            "Rename the symbol at point to NEWNAME, everywhere the language server\nfinds it."
        ),
        cmd!(
            "refactor",
            refactor,
            CmdFlags::NONE,
            "BEG &optional END RKIND INTERACTIVE",
            "Find refactoring actions between BEG and END, and offer to run them.\nInteractively, BEG and END are the region, or the diagnostics at point, or\nthe expression at point."
        ),
        cmd!(
            "eglot-format-buffer",
            format_buffer,
            CmdFlags::CHANGES,
            "",
            "Format contents of current buffer."
        ),
        cmd!(
            "eglot-format",
            format,
            CmdFlags::CHANGES,
            "&optional BEG END ON-TYPE-FORMAT",
            "Format region BEG END, or the whole buffer if the region is not active."
        ),
    ];
    for (name, run) in [
        (
            "refactor-organize-imports",
            organize_imports as crate::command::CommandFn,
        ),
        ("refactor-extract", extract),
        ("refactor-inline", inline),
        ("refactor-rewrite", rewrite),
        ("refactor-quickfix", quickfix),
        ("refactor-fix-all", fix_all),
    ] {
        v.push(crate::command::CommandSpec {
            name,
            doc: "Execute refactorings of this command's kind between BEG and END.",
            args: "BEG &optional END",
            run,
            flags: CmdFlags::NONE,
        });
    }
    v
}

// ----------------------------------------------------------------
// Applying edits.

/// Identity and revision of a document that may change during a prompt or
/// RPC. Both buffer slots and server connections have unique generations.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Revision {
    buffer: BufferId,
    tick: u64,
    server: Option<super::ServerId>,
}

impl Revision {
    fn capture(ed: &Editor, buffer: BufferId) -> Self {
        Self {
            buffer,
            tick: ed.buf(buffer).text.tick(),
            server: super::managing(ed, buffer),
        }
    }

    fn check(self, ed: &Editor) -> CmdResult {
        if !ed.buffers.contains_key(self.buffer) || self != Self::capture(ed, self.buffer) {
            return Err(CmdError::user(
                "[eglot] Document changed while awaiting edits",
            ));
        }
        Ok(())
    }
}

/// All coordinates refer to one snapshot. A stable sort puts insertions
/// before a replacement at the same offset. Applying in reverse preserves
/// the original order of multiple insertions at one position.
struct Batch<'a> {
    base: Revision,
    replacements: Vec<(std::ops::Range<usize>, &'a str)>,
}

impl<'a> Batch<'a> {
    fn new(ed: &Editor, b: BufferId) -> Self {
        Self {
            base: Revision::capture(ed, b),
            replacements: Vec::new(),
        }
    }

    fn add(
        &mut self,
        ed: &Editor,
        edits: &'a [TextEdit],
        version: Option<i64>,
        unit: ColumnUnit,
    ) -> CmdResult {
        let b = self.base.buffer;
        let buf = ed.buf(b);
        let text = &buf.text;
        let pending = text.lsp_changes_pending();
        if let (Some(v), Some(m)) = (version, &buf.lsp)
            && (v != m.docver || pending)
        {
            return Err(super::jsonrpc_error(&format!(
                "Edits on ‘{}’ require version {v}, have {}",
                buf.name,
                m.docver + i64::from(pending)
            )));
        }
        for edit in edits {
            let pos = |p: types::Position| {
                let line = p.line as usize;
                let col = p.character as usize;
                let at = text.from_lsp_position(line, col, unit);
                // Eglot clamps columns beyond EOL. A position inside a
                // UTF-8 character or surrogate pair cannot be rounded.
                if at < text.len()
                    && text.char_at(at) != Some('\n')
                    && text.column_in(at, unit) != col
                {
                    return Err(CmdError::user("[eglot] Edit splits a character"));
                }
                Ok(at)
            };
            let r = pos(edit.range.start)?..pos(edit.range.end)?;
            if r.start > r.end
                || (edit.range.start.line, edit.range.start.character)
                    > (edit.range.end.line, edit.range.end.character)
            {
                return Err(CmdError::user("[eglot] Reversed edit range"));
            }
            self.replacements.push((r, &edit.new_text));
        }
        Ok(())
    }

    fn validate(&mut self, ed: &Editor) -> CmdResult {
        self.base.check(ed)?;
        let b = self.base.buffer;
        if !self.replacements.is_empty() && ed.buf(b).is_read_only() {
            return Err(ed.read_only_error(b));
        }
        let t = &ed.buf(b).text;
        if self
            .replacements
            .iter()
            .any(|(r, _)| r.start < t.point_min() || r.end > t.point_max())
        {
            return Err(CmdError::user("[eglot] Edit outside accessible buffer"));
        }
        self.replacements.sort_by_key(|(r, _)| (r.start, r.end));
        if self
            .replacements
            .windows(2)
            .any(|pair| pair[0].0.end > pair[1].0.start)
        {
            return Err(CmdError::user("[eglot] Overlapping edits"));
        }
        Ok(())
    }

    /// No prompts or event pumping between validation and application.
    fn apply(self, ed: &mut Editor, silent: bool) -> CmdResult {
        let n = self.replacements.len();
        if n == 0 {
            return Ok(());
        }
        let b = self.base.buffer;
        let name = ed.buf(b).name.clone();
        if !silent {
            ed.message(format!("Applying {n} edits to `{name}'..."));
        }
        for (range, text) in self.replacements.into_iter().rev() {
            replace_min(ed, b, range, text)?;
        }
        if !silent {
            ed.message(format!("Applying {n} edits to `{name}'...done"));
        }
        Ok(())
    }
}

/// Replaces `range` with `new`, changing only what differs, as
/// `replace-region-contents` does, so markers on unchanged text stay.
fn replace_min(
    ed: &mut Editor,
    b: BufferId,
    range: std::ops::Range<usize>,
    new: &str,
) -> CmdResult {
    let old = ed.buf(b).text.slice_string(range.clone());
    let mut pre = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(pre) || !new.is_char_boundary(pre) {
        pre -= 1;
    }
    let max = (old.len() - pre).min(new.len() - pre);
    let mut suf = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(max)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - suf) || !new.is_char_boundary(new.len() - suf) {
        suf -= 1;
    }
    let r = range.start + pre..range.end - suf;
    let n = &new[pre..new.len() - suf];
    if r.is_empty() && n.is_empty() {
        return Ok(());
    }
    // Point moves as Emacs's `replace_range` moves it: to the end of the
    // new text from the end of what it replaces or inside it (an insertion
    // at point included, as `insert` would), and with the text after.
    let pt = ed.buf(b).point();
    let moved = (r.start < pt || pt == r.end).then(|| r.start + n.len() + pt.saturating_sub(r.end));
    let text = &mut ed.buf_mut(b).text;
    // Eglot undoes a replacement back to the original point, even if
    // trimming its common prefix reduces the actual edit to an insertion.
    // A pure deletion, however, is undone with point after the restored text.
    if new.is_empty() {
        text.set_point(r.end);
    } else if !range.is_empty() {
        text.record_undo_point();
    }
    if let Err(e) = text.replace(r, n) {
        text.set_point(pt);
        return Err(ed.text_error(b, e));
    }
    text.set_point(moved.unwrap_or(pt));
    Ok(())
}

/// `eglot--apply-lsp-edits`: applies a server's text edits to buffer `b`
/// as one step, after checking the document version they are for.
/// Unless `silent`, says `Applying N edits to `NAME'...done`.
pub fn apply_text_edits(
    ed: &mut Editor,
    b: BufferId,
    edits: &[TextEdit],
    version: Option<i64>,
) -> CmdResult {
    apply_text_edits_quietly(ed, b, edits, version, false)
}

pub fn apply_text_edits_quietly(
    ed: &mut Editor,
    b: BufferId,
    edits: &[TextEdit],
    version: Option<i64>,
    silent: bool,
) -> CmdResult {
    apply_edits_in_unit(ed, b, edits, version, silent, super::unit_of(ed, b))
}

fn apply_edits_in_unit(
    ed: &mut Editor,
    b: BufferId,
    edits: &[TextEdit],
    version: Option<i64>,
    silent: bool,
    unit: ColumnUnit,
) -> CmdResult {
    let mut batch = Batch::new(ed, b);
    batch.add(ed, edits, version, unit)?;
    batch.validate(ed)?;
    batch.apply(ed, silent)
}

/// An operation of a changeset, with the file it is about.
#[derive(Clone, Debug)]
enum Op {
    Edit {
        path: PathBuf,
        version: Option<i64>,
        edits: Vec<TextEdit>,
    },
    Create {
        path: PathBuf,
        overwrite: bool,
        skip_existing: bool,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        overwrite: bool,
        skip_existing: bool,
    },
    Delete {
        path: PathBuf,
        recursive: bool,
        skip_missing: bool,
    },
}

impl Op {
    /// `refactor-describe`.
    fn describe(&self) -> String {
        match self {
            // eglot gives refactor.el the edits as a function, made only
            // when applied, so it has no count to give.
            Op::Edit { path, .. } => format!("Change `{}'", path.display()),
            Op::Create { path, .. } => format!("Create `{}'", path.display()),
            Op::Rename { from, to, .. } => {
                format!("Rename `{}' to `{}'", from.display(), to.display())
            }
            Op::Delete { path, .. } => format!("Delete `{}'", path.display()),
        }
    }
}

fn path_of(uri: &str) -> Result<PathBuf, CmdError> {
    noel_lsp::uri_to_path(uri)
        .ok_or_else(|| CmdError::user(format!("[eglot] Unsupported URI ‘{uri}’")))
}

fn ops_of(edit: &WorkspaceEdit) -> Result<Vec<Op>, CmdError> {
    edit.changes
        .iter()
        .map(|c| {
            Ok(match c {
                DocumentChange::Edit {
                    uri,
                    version,
                    edits,
                } => Op::Edit {
                    path: path_of(uri)?,
                    version: *version,
                    edits: edits.clone(),
                },
                DocumentChange::Create {
                    uri,
                    overwrite,
                    ignore_if_exists,
                } => Op::Create {
                    path: path_of(uri)?,
                    overwrite: *overwrite,
                    skip_existing: *ignore_if_exists,
                },
                DocumentChange::Rename {
                    old_uri,
                    new_uri,
                    overwrite,
                    ignore_if_exists,
                } => Op::Rename {
                    from: path_of(old_uri)?,
                    to: path_of(new_uri)?,
                    overwrite: *overwrite,
                    skip_existing: *ignore_if_exists,
                },
                DocumentChange::Delete {
                    uri,
                    recursive,
                    ignore_if_not_exists,
                } => Op::Delete {
                    path: path_of(uri)?,
                    recursive: *recursive,
                    skip_missing: *ignore_if_not_exists,
                },
            })
        })
        .collect()
}

/// A deletion can cover a whole directory. A symlink, on the other
/// hand, is removed by name and leaves its target alone.
fn delete_targets(ed: &Editor, path: &Path, recursive: bool) -> Result<Vec<BufferId>, CmdError> {
    let real = (!path.is_symlink()).then(|| crate::files::truename(path));
    let mut visiting = Vec::new();
    for &b in &ed.buffer_list {
        let Some(f) = &ed.buf(b).file else { continue };
        let matches =
            |file: &Path, target: &Path| file == target || (recursive && file.starts_with(target));
        if matches(&f.path, path) || real.as_ref().is_some_and(|p| matches(&f.truename, p)) {
            if ed.buf(b).is_modified() {
                return Err(CmdError::user(format!(
                    "Buffer {} has unsaved changes",
                    ed.buf(b).name
                )));
            }
            visiting.push(b);
        }
    }
    Ok(visiting)
}

/// Resolve every text target before modifying the first. Resolving a
/// subsequent path can show a prompt or reload an existing buffer.
fn apply_documents(ed: &mut Editor, ops: &[Op], sid: Option<super::ServerId>) -> CmdResult {
    let mut batches = Vec::<Batch>::new();
    let mut indices = std::collections::HashMap::new();
    for op in ops {
        let Op::Edit {
            path,
            version,
            edits,
        } = op
        else {
            unreachable!()
        };
        let b = crate::files::find_file_noselect(ed, path)?;
        let index = *indices.entry(b).or_insert_with(|| {
            batches.push(Batch::new(ed, b));
            batches.len() - 1
        });
        let unit = sid
            .and_then(|id| ed.lsp.servers.get(&id))
            .map_or_else(|| super::unit_of(ed, b), |s| s.unit);
        let managed = ed
            .buf(b)
            .lsp
            .as_ref()
            .is_some_and(|m| sid.is_none_or(|id| m.server == id));
        if !managed && version.is_some() {
            return Err(CmdError::user(format!(
                "[eglot] Cannot verify version of {}",
                ed.buf(b).name
            )));
        }
        if (managed && version.is_none() && ed.buf(b).text.lsp_changes_pending())
            || (!managed && sid.is_some() && ed.buf(b).is_modified())
        {
            return Err(CmdError::user(format!(
                "[eglot] Unsent changes in {}",
                ed.buf(b).name
            )));
        }
        batches[index].add(ed, edits, *version, unit)?;
    }
    for batch in &mut batches {
        batch.validate(ed)?;
    }
    for batch in batches {
        let b = batch.base.buffer;
        ed.buf_mut(b).text.undo_boundary();
        batch.apply(ed, false)?;
        ed.buf_mut(b).text.undo_boundary();
    }
    Ok(())
}

/// Carries an operation out (`refactor--apply-operation`).
fn apply_op(ed: &mut Editor, op: &Op, sid: Option<super::ServerId>) -> CmdResult {
    match op {
        Op::Edit { .. } => apply_documents(ed, std::slice::from_ref(op), sid),
        Op::Create {
            path,
            overwrite,
            skip_existing,
        } => {
            let exists = path.exists();
            if exists && !overwrite && !skip_existing {
                return Err(CmdError::user(format!(
                    "File {} already exists",
                    path.display()
                )));
            }
            if !exists || *overwrite {
                if let Some(d) = path.parent() {
                    std::fs::create_dir_all(d).map_err(|e| CmdError::user(e.to_string()))?;
                }
                std::fs::write(path, "").map_err(|e| CmdError::user(e.to_string()))?;
            }
            Ok(())
        }
        Op::Rename {
            from,
            to,
            overwrite,
            skip_existing,
        } => {
            let exists = to.exists();
            if exists && !overwrite && !skip_existing {
                return Err(CmdError::user(format!(
                    "File {} already exists",
                    to.display()
                )));
            }
            if exists && *skip_existing && !overwrite {
                return Ok(());
            }
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|e| CmdError::user(e.to_string()))?;
            }
            std::fs::rename(from, to).map_err(|e| CmdError::user(e.to_string()))?;
            // The buffer visiting it follows it.
            if let Some(b) = crate::files::find_file_buffer(ed, from) {
                super::unmanage(ed, b, true);
                let truename = crate::files::truename(to);
                if let Some(f) = &mut ed.buf_mut(b).file {
                    f.path = to.clone();
                    f.truename = truename;
                }
                let base = to
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ed.buf_mut(b).name = ed.generate_new_buffer_name(&base);
                super::visited(ed, b);
            }
            Ok(())
        }
        Op::Delete {
            path,
            recursive,
            skip_missing,
        } => {
            if !path.exists() && !path.is_symlink() {
                return if *skip_missing {
                    Ok(())
                } else {
                    Err(CmdError::user(format!(
                        "File {} does not exist",
                        path.display()
                    )))
                };
            }
            let visiting = delete_targets(ed, path, *recursive)?;
            let r = if path.is_dir() && !path.is_symlink() {
                if *recursive {
                    std::fs::remove_dir_all(path)
                } else {
                    std::fs::remove_dir(path)
                }
            } else {
                std::fs::remove_file(path)
            };
            r.map_err(|e| CmdError::user(e.to_string()))?;
            for b in visiting {
                crate::commands::buffers::kill_buffer_internal(ed, b);
            }
            Ok(())
        }
    }
}

/// `refactor-apply-changeset`: applies a workspace edit, after asking as
/// `refactor-confirmation` says. `origin` names the command that asked
/// for it. Declining applies nothing and says nothing: the reason is
/// returned, for a server that asked.
pub fn apply_workspace_edit(
    ed: &mut Editor,
    edit: &WorkspaceEdit,
    _origin: &str,
) -> Result<Option<&'static str>, CmdError> {
    apply_server_edit(ed, edit, super::managing(ed, ed.current))
}

pub(super) fn apply_server_edit(
    ed: &mut Editor,
    edit: &WorkspaceEdit,
    sid: Option<super::ServerId>,
) -> Result<Option<&'static str>, CmdError> {
    let ops = ops_of(edit)?;
    let decision = ed.get::<s::RefactorConfirmation>();
    let all_edits = ops.iter().all(|o| matches!(o, Op::Edit { .. }));
    let peaceful = all_edits
        && ops.iter().all(|o| match o {
            Op::Edit { path, .. } => crate::files::find_file_buffer(ed, path).is_some(),
            _ => false,
        });
    let ask = match decision.as_str() {
        "nil" => false,
        "maybe-summary" | "maybe-diff" => !peaceful,
        _ => true,
    };
    if ask {
        let targets: Vec<_> = ops
            .iter()
            .filter_map(|op| {
                let Op::Edit { path, .. } = op else {
                    return None;
                };
                crate::files::find_file_buffer(ed, path).map(|b| (path, Revision::capture(ed, b)))
            })
            .collect();
        let list = ops
            .iter()
            .map(|o| format!("  {}", o.describe()))
            .collect::<Vec<_>>()
            .join("\n");
        if !ed.y_or_n_p(&format!("These changes will be made:\n{list}\nProceed?"))? {
            return Ok(Some("decision to decline"));
        }
        for (path, base) in targets {
            base.check(ed)?;
            if crate::files::find_file_buffer(ed, path) != Some(base.buffer) {
                return Err(CmdError::user("[eglot] Edit target changed"));
            }
        }
    }
    if sid.is_some_and(|id| {
        !ed.lsp
            .servers
            .get(&id)
            .is_some_and(|s| s.state == super::State::Running)
    }) {
        return Err(CmdError::user("[eglot] Server disconnected"));
    }
    if all_edits {
        apply_documents(ed, &ops, sid)?;
        ed.message("Refactoring applied");
        return Ok(None);
    }
    // Refuse a destructive changeset before applying earlier operations.
    // Check again at deletion time in case an edit or rename intervened.
    for op in &ops {
        if let Op::Delete {
            path, recursive, ..
        } = op
            && path.exists()
        {
            delete_targets(ed, path, *recursive)?;
        }
    }
    for (index, op) in ops.iter().enumerate() {
        if let Err(e) = apply_op(ed, op, sid) {
            if index == 0 {
                return Err(e);
            }
            return Err(CmdError::user(format!(
                "{} failed after {index} of {} operations: {e}",
                op.describe(),
                ops.len()
            )));
        }
        match op {
            Op::Edit { .. } => {}
            op => {
                // "Create `x'" says "Created `x'".
                let d = op.describe();
                let (verb, rest) = d.split_once(' ').unwrap_or((&d, ""));
                ed.message(format!("{verb}d {rest}"));
            }
        }
    }
    ed.message("Refactoring applied");
    Ok(None)
}

// ----------------------------------------------------------------
// Renaming.

fn server(ed: &Editor) -> Result<super::ServerId, CmdError> {
    super::managing(ed, ed.current)
        .filter(|_| !super::stays_out_of(ed, "refactor"))
        .ok_or_else(|| CmdError::user("No backend can rename the symbol at point"))
}

/// `refactor-backend-rename-bounds` for eglot: `prepareRename`'s range
/// where the server has it, else the symbol at point.
fn rename_bounds(
    ed: &mut Editor,
    sid: super::ServerId,
) -> Result<Option<std::ops::Range<usize>>, CmdError> {
    let b = ed.current;
    let pt = ed.point();
    let Some(cap) = super::server_capable(ed, sid, &["renameProvider"]) else {
        return Ok(None);
    };
    let symbol = || super::xref::symbol_at(ed, b, pt).map(|(_, r)| r);
    if cap.get("prepareProvider").and_then(Value::as_bool) == Some(true) {
        let params = super::position_params(ed, b, pt);
        let base = Revision::capture(ed, b);
        let v = super::request(ed, sid, "textDocument/prepareRename", params)?;
        base.check(ed)?;
        if v.is_null() {
            return Ok(None);
        }
        if let Some(r) = v
            .get("range")
            .cloned()
            .and_then(|r| serde_json::from_value(r).ok())
        {
            return Ok(Some(super::range_of(ed, b, r)));
        }
        if v.get("defaultBehavior").is_some() {
            return Ok(super::xref::symbol_at(ed, b, pt).map(|(_, r)| r));
        }
        if let Ok(r) = serde_json::from_value::<types::Range>(v) {
            return Ok(Some(super::range_of(ed, b, r)));
        }
        return Ok(None);
    }
    Ok(symbol())
}

pub fn rename(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    let sid = server(ed)?;
    let base = Revision::capture(ed, ed.current);
    let Some(bounds) = rename_bounds(ed, sid)? else {
        return Err(CmdError::user("No backend can rename the symbol at point"));
    };
    let b = ed.current;
    let pt = ed.point();
    let sym = ed.buf(b).text.slice_string(bounds);
    let opts = ReadOpts {
        defaults: vec![sym.clone()],
        ..ReadOpts::default()
    };
    let new = ed.read_from_minibuffer(&format!("Rename `{sym}' to: "), opts)?;
    base.check(ed)?;
    let new = new.trim().to_string();
    let mut params = super::position_params(ed, b, pt);
    params["newName"] = json!(new);
    let v = super::request(ed, sid, "textDocument/rename", params)?;
    base.check(ed)?;
    apply_workspace_edit(ed, &WorkspaceEdit::from_json(&v), "refactor-rename").map(|_| ())
}

// ----------------------------------------------------------------
// Code actions.

/// `eglot--refactor-kinds`: refactor.el's kinds and LSP's.
const KINDS: &[(&str, &str)] = &[
    ("quickfix", "quickfix"),
    ("refactor", "refactor"),
    ("extract", "refactor.extract"),
    ("inline", "refactor.inline"),
    ("rewrite", "refactor.rewrite"),
    ("move", "refactor.move"),
    ("source", "source"),
    ("organize-imports", "source.organizeImports"),
    ("fix-all", "source.fixAll"),
];

/// `refactor--bounds`: the region, or the span of the diagnostics at
/// point, or the expression at point, or point.
fn bounds(ed: &mut Editor) -> std::ops::Range<usize> {
    if ed.region_active()
        && let Some(r) = ed.cur().region()
    {
        return r;
    }
    let b = ed.current;
    let pt = ed.point();
    let diags: Vec<_> = super::flymake::diagnostics(ed, b)
        .into_iter()
        .filter(|d| d.range.start <= pt && pt <= d.range.end)
        .collect();
    if !diags.is_empty() {
        let s = diags.iter().map(|d| d.range.start).min().unwrap();
        let e = diags.iter().map(|d| d.range.end).max().unwrap();
        return s..e;
    }
    super::xref::symbol_at(ed, b, pt).map_or(pt..pt, |(_, r)| r)
}

/// Asks for the code actions in `range`, of `kind` if given.
fn actions(
    ed: &mut Editor,
    range: std::ops::Range<usize>,
    kind: Option<&str>,
) -> Result<Vec<types::CodeAction>, CmdError> {
    let sid = server(ed)?;
    if super::server_capable(ed, sid, &["codeActionProvider"]).is_none() {
        return Ok(Vec::new());
    }
    let b = ed.current;
    // The server's own diagnostics in the range, as it sent them.
    let lsp_diags: Vec<Value> = super::flymake::diagnostics(ed, b)
        .into_iter()
        .filter(|d| d.range.start <= range.end && range.start <= d.range.end)
        .map(|d| {
            let mut v = json!({
                "range": super::range(ed, b, d.range.clone()),
                "message": d.message,
                "severity": match d.kind {
                    super::flymake::Kind::Error => 1,
                    super::flymake::Kind::Warning => 2,
                    super::flymake::Kind::Note => 3,
                },
            });
            if let Some(src) = &d.origin {
                v["source"] = json!(src);
            }
            if let Some(c) = &d.code {
                v["code"] = json!(c);
            }
            v
        })
        .collect();
    let mut context = json!({"diagnostics": lsp_diags});
    if let Some(k) = kind
        && let Some((_, lsp)) = KINDS.iter().find(|(r, _)| *r == k)
    {
        context["only"] = json!([lsp]);
    }
    let params = json!({
        "textDocument": super::text_document(ed, b),
        "range": super::range(ed, b, range),
        "context": context,
    });
    let v = super::request(ed, sid, "textDocument/codeAction", params)?;
    let mut acts = types::code_actions(&v);
    acts.retain(|a| a.disabled.is_none());
    if let Some(k) = kind {
        // A kind's actions are those of it and its sub-kinds.
        let lsp = KINDS.iter().find(|(r, _)| *r == k).map(|(_, l)| *l);
        if let Some(lsp) = lsp {
            acts.retain(|a| {
                a.kind
                    .as_deref()
                    .is_none_or(|ak| ak == lsp || ak.starts_with(&format!("{lsp}.")))
            });
        }
    }
    Ok(acts)
}

/// `eglot-execute`: an action's edit, then its command; one with
/// neither is resolved first if the server can.
fn execute(ed: &mut Editor, action: &types::CodeAction, origin: &str) -> CmdResult {
    let sid = server(ed)?;
    let mut action = action.clone();
    if action.edit.is_none()
        && action.command.is_none()
        && super::server_capable(ed, sid, &["codeActionProvider", "resolveProvider"]).is_some()
    {
        let base = Revision::capture(ed, ed.current);
        let v = super::request(ed, sid, "codeAction/resolve", action.raw.clone())?;
        base.check(ed)?;
        if let Some(a) = types::code_actions(&json!([v])).into_iter().next() {
            action = a;
        }
    }
    if let Some(e) = &action.edit
        && apply_workspace_edit(ed, e, origin)?.is_some()
    {
        return Ok(());
    }
    if let Some(c) = &action.command {
        let mut params = json!({"command": c.command});
        if let Some(a) = &c.arguments {
            params["arguments"] = json!(a);
        }
        super::request(ed, sid, "workspace/executeCommand", params)?;
    }
    Ok(())
}

/// `refactor` with a kind: the actions found, run or chosen among.
fn refactor_kind(ed: &mut Editor, kind: Option<&str>, origin: &str) -> CmdResult {
    server(ed)?;
    let range = bounds(ed);
    let base = Revision::capture(ed, ed.current);
    let acts = actions(ed, range, kind)?;
    if acts.is_empty() {
        return Err(CmdError::user(match kind {
            Some(k) => format!("No \"{k}\" refactorings here"),
            None => "No refactorings here".to_string(),
        }));
    }
    let chosen = if acts.len() == 1 {
        acts[0].clone()
    } else {
        let default = acts
            .iter()
            .find(|a| a.is_preferred)
            .unwrap_or(&acts[0])
            .title
            .clone();
        let titles: Vec<String> = acts.iter().map(|a| a.title.clone()).collect();
        let pick = ed.completing_read(
            &format!("Pick a refactoring (default {default}): "),
            titles,
            Require::Yes,
            "",
            HistKind::Minibuffer,
            vec![default],
        )?;
        acts.iter()
            .find(|a| a.title == pick)
            .cloned()
            .unwrap_or_else(|| acts[0].clone())
    };
    base.check(ed)?;
    execute(ed, &chosen, origin)
}

pub fn refactor(ed: &mut Editor, arg: PrefixArg) -> CmdResult {
    let kind = if arg.is_none() {
        None
    } else {
        let names: Vec<String> = KINDS.iter().map(|(k, _)| k.to_string()).collect();
        Some(ed.completing_read(
            "Kind of refactoring: ",
            names,
            Require::Yes,
            "",
            HistKind::Minibuffer,
            vec![],
        )?)
    };
    refactor_kind(ed, kind.as_deref(), "refactor")
}

pub fn organize_imports(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    refactor_kind(ed, Some("organize-imports"), "refactor-organize-imports")
}

pub fn extract(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    refactor_kind(ed, Some("extract"), "refactor-extract")
}

pub fn inline(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    refactor_kind(ed, Some("inline"), "refactor-inline")
}

pub fn rewrite(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    refactor_kind(ed, Some("rewrite"), "refactor-rewrite")
}

pub fn quickfix(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    refactor_kind(ed, Some("quickfix"), "refactor-quickfix")
}

pub fn fix_all(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    refactor_kind(ed, Some("fix-all"), "refactor-fix-all")
}

// ----------------------------------------------------------------
// Formatting.

/// `eglot-format`'s formatting options, from the buffer's settings.
fn options(ed: &Editor, b: BufferId) -> Value {
    json!({
        "tabSize": ed.get_in::<s::TabWidth>(b),
        "insertSpaces": !ed.get_in::<s::IndentTabsMode>(b),
        "insertFinalNewline": ed.get_in::<s::RequireFinalNewline>(b),
        "trimFinalNewlines": false,
    })
}

/// What to format.
enum What {
    Buffer,
    Range(std::ops::Range<usize>),
    /// The character just typed, at this position.
    OnType(usize, char),
}

/// `eglot-format`: asks the server for edits and applies them.
fn format_with(ed: &mut Editor, what: What, timeout: Option<Duration>) -> CmdResult {
    let b = ed.current;
    let sid = super::managing(ed, b)
        .ok_or_else(|| CmdError::user("[eglot] No current JSON-RPC connection"))?;
    let (method, cap, extra) = match &what {
        What::Buffer => (
            "textDocument/formatting",
            "documentFormattingProvider",
            json!({}),
        ),
        What::Range(r) => (
            "textDocument/rangeFormatting",
            "documentRangeFormattingProvider",
            json!({"range": super::range(ed, b, r.clone())}),
        ),
        What::OnType(p, c) => (
            "textDocument/onTypeFormatting",
            "documentOnTypeFormattingProvider",
            json!({"position": super::position(ed, b, *p), "ch": c.to_string()}),
        ),
    };
    if super::server_capable(ed, sid, &[cap]).is_none() {
        return Err(CmdError::user(format!(
            "[eglot] Unsupported or ignored LSP capability ‘:{cap}’"
        )));
    }
    let mut params =
        json!({"textDocument": super::text_document(ed, b), "options": options(ed, b)});
    if let (Some(p), Some(e)) = (params.as_object_mut(), extra.as_object()) {
        for (k, v) in e {
            p.insert(k.clone(), v.clone());
        }
    }
    let base = Revision::capture(ed, b);
    let v = match timeout {
        Some(t) => match super::request_within(ed, sid, method, params, t)? {
            Ok(v) => v,
            Err((_, e)) => return Err(CmdError::user(format!("[eglot] {}", e.message))),
        },
        None => super::request(ed, sid, method, params)?,
    };
    let edits: Vec<TextEdit> = serde_json::from_value(v).unwrap_or_default();
    base.check(ed)?;
    let silent = matches!(what, What::OnType(..));
    apply_text_edits_quietly(ed, b, &edits, None, silent)
}

pub fn format_buffer(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    format_with(ed, What::Buffer, None)
}

pub fn format(ed: &mut Editor, _arg: PrefixArg) -> CmdResult {
    if ed.region_active()
        && let Some(r) = ed.cur().region()
    {
        return format_with(ed, What::Range(r), None);
    }
    format_with(ed, What::Buffer, None)
}

/// `eglot--post-self-insert-hook`: typing one of the server's
/// `documentOnTypeFormattingProvider` triggers formats there.
pub fn after_self_insert(ed: &mut Editor, c: char) {
    let b = ed.current;
    let Some(sid) = super::managing(ed, b) else {
        return;
    };
    let Some(cap) = super::server_capable(ed, sid, &["documentOnTypeFormattingProvider"]) else {
        return;
    };
    let first = cap
        .get("firstTriggerCharacter")
        .and_then(Value::as_str)
        .and_then(|s| s.chars().next());
    let more = cap
        .get("moreTriggerCharacter")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default();
    let hit = first == Some(c)
        || more
            .iter()
            .any(|m| m.as_str() == Some(c.encode_utf8(&mut [0; 4])));
    if hit {
        let pt = ed.point();
        if let Err(e) = format_with(ed, What::OnType(pt, c), None) {
            ed.report_error("eglot-format", &e);
        }
    }
}

/// `format-on-save = { eglot = true }`: formats buffer `b` before it is
/// written, as `eglot-format-buffer` in `before-save-hook` would.
/// `C-g` and `noel-format-timeout` cancel the save; a server error is
/// shown and the save goes on.
pub fn format_before_save(ed: &mut Editor, b: BufferId) -> CmdResult {
    if super::managing(ed, b).is_none() {
        return Ok(());
    }
    let secs = ed.get_in::<s::FormatTimeout>(b);
    let timeout = (secs > 0).then(|| Duration::from_secs(secs as u64));
    let cur = ed.current;
    ed.current = b;
    let r = format_with(
        ed,
        What::Buffer,
        timeout.or(Some(Duration::from_secs(3600))),
    );
    ed.current = cur;
    match r {
        Err(CmdError::Quit) => Err(CmdError::Quit),
        Err(CmdError::User(e)) if e.contains("\"Timed out\"") => Err(CmdError::user(format!(
            "eglot-format-buffer timed out after {secs} seconds"
        ))),
        Err(e) => {
            ed.report_error("eglot-format-buffer", &e);
            Ok(())
        }
        Ok(()) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Harness;

    // Only a headless test can retain the in-flight edit across killing
    // and revisiting its document under the same name and version.
    #[test]
    fn pending_batch_rejects_changes_and_reopened_file() {
        let mut h = Harness::new().file("main.txt", "hello\n");
        let old = h.ed.current;
        let mut batch = Batch::new(&h.ed, old);
        batch.replacements.push((0..5, "different"));
        batch.validate(&h.ed).unwrap();
        h.type_keys("C-x k RET C-x C-f main.txt RET");
        assert_ne!(old, h.ed.current);
        assert!(batch.validate(&h.ed).is_err());
        assert_eq!(h.text(), "hello\n");

        let mut batch = Batch::new(&h.ed, h.ed.current);
        batch.replacements.push((0..5, "different"));
        h.type_keys("x C-/");
        assert_eq!(h.text(), "hello\n");
        assert!(batch.validate(&h.ed).is_err());
    }
}
