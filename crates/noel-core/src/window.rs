//! Windows and the window tree (design §13.1).
//!
//! The frame is a tree of splits whose leaves are windows, plus the
//! one-line minibuffer window at the bottom, which is not in the tree.
//! Sizes are total sizes: a window's height includes its mode line, and a
//! window with a neighbor on its right gives its last column to the `|`
//! divider.

use noel_text::MarkerId;
use slotmap::new_key_type;

use crate::buffer::BufferId;

new_key_type! {
    pub struct WindowId;
}

/// Split direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    /// Children are stacked top to bottom (`C-x 2`).
    Vertical,
    /// Children are side by side (`C-x 3`).
    Horizontal,
}

/// A rectangle in screen cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Rect {
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

/// One screen row of a window's last layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RowInfo {
    /// Buffer position of the first character on the row.
    pub start: usize,
    /// Position just after the last character on the row (the start of
    /// the next row, or after the newline that ends it).
    pub end: usize,
    /// The row ends with a continuation glyph.
    pub continued: bool,
    /// The row starts in the middle of a logical line.
    pub continuation: bool,
}

/// A buffer the window showed before, for `C-x <left>`, and for restoring
/// point when the buffer is shown again (`switch-to-buffer-preserve-window-point`).
#[derive(Clone, Copy, Debug)]
pub struct PrevBuffer {
    pub buffer: BufferId,
    pub start: MarkerId,
    pub point: MarkerId,
}

/// What `quit-window` (`q` in `*Help*`) does with a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuitRestore {
    /// The window was created to show the buffer: delete it.
    Delete,
    /// The window showed another buffer before: show it again.
    PreviousBuffer,
}

pub struct Window {
    pub number: usize,
    pub buffer: BufferId,
    /// Window point, a marker in the buffer's text. For the selected
    /// window, the buffer's own point is authoritative instead.
    pub point: MarkerId,
    /// Window start, always at the start of a screen row.
    pub start: MarkerId,
    pub hscroll: usize,
    pub prev_buffers: Vec<PrevBuffer>,
    pub next_buffers: Vec<BufferId>,
    /// Rows from the last redisplay.
    pub rows: Vec<RowInfo>,
    /// Text area size at the last redisplay.
    pub text_width: u16,
    pub text_height: u16,
    /// Set by commands that chose the window start themselves (scrolling),
    /// so redisplay keeps it and moves point instead if needed.
    pub force_start: bool,
    pub quit_restore: Option<QuitRestore>,
    /// Increases each time the window is selected (`window-use-time`).
    pub use_time: u64,
    /// Dedicated to its buffer, shown as `d` in the mode line.
    pub dedicated: bool,
    /// Cached raw tree-sitter highlight spans for this window's last visible
    /// range, avoiding redundant query runs on pure cursor/mode-line redraws.
    pub highlight_cache: Option<HighlightCache>,
}

#[derive(Clone, Debug)]
pub struct HighlightCache {
    pub buffer: BufferId,
    pub text_tick: u64,
    pub syntax_gen: u64,
    pub query_gen: u64,
    pub lang: noel_syntax::Lang,
    pub hide_markup: bool,
    pub fontify_colors: bool,
    pub treesit: bool,
    pub dark: bool,
    pub face_overrides: std::sync::Arc<std::collections::HashMap<String, crate::face::Face>>,
    pub range: std::ops::Range<usize>,
    pub spans: std::sync::Arc<[(std::ops::Range<usize>, crate::face::Face)]>,
}

#[derive(Clone, Debug)]
pub enum Node {
    Leaf(WindowId),
    Split {
        dir: Dir,
        children: Vec<(Node, u16)>,
    },
}

/// Errors from window operations, worded as Emacs words them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WindowError {
    TooSmallToSplit,
    OnlyWindow,
    CannotResize,
}

/// Minimum sizes, from `window-min-height` and `window-min-width`.
#[derive(Clone, Copy, Debug)]
pub struct MinSize {
    pub height: u16,
    pub width: u16,
}

impl MinSize {
    /// `window-safe-min-height` and `window-safe-min-width`: the sizes
    /// Emacs lets windows shrink to when a frame has no room for more.
    pub const SAFE: MinSize = MinSize {
        height: 1,
        width: 2,
    };
}

impl Default for MinSize {
    fn default() -> MinSize {
        MinSize {
            height: 4,
            width: 10,
        }
    }
}

/// The window tree of the frame (without the minibuffer window).
#[derive(Clone, Debug)]
pub struct WindowTree {
    pub root: Node,
    pub width: u16,
    pub height: u16,
    /// The layout and height from before the echo area grew, which it
    /// gets back when the echo area shrinks again, as Emacs's windows get
    /// their normal sizes back. Changing the layout forgets it.
    pub mini_saved: Option<(u16, Node)>,
}

impl Node {
    fn leaves_into(&self, out: &mut Vec<WindowId>) {
        match self {
            Node::Leaf(w) => out.push(*w),
            Node::Split { children, .. } => {
                for (c, _) in children {
                    c.leaves_into(out);
                }
            }
        }
    }

    fn contains(&self, w: WindowId) -> bool {
        match self {
            Node::Leaf(x) => *x == w,
            Node::Split { children, .. } => children.iter().any(|(c, _)| c.contains(w)),
        }
    }

    /// Minimum size of this subtree along `dir`.
    fn min_size(&self, dir: Dir, min: MinSize) -> u16 {
        match self {
            Node::Leaf(_) => match dir {
                Dir::Vertical => min.height,
                Dir::Horizontal => min.width,
            },
            Node::Split { dir: d, children } if *d == dir => {
                children.iter().map(|(c, _)| c.min_size(dir, min)).sum()
            }
            Node::Split { children, .. } => children
                .iter()
                .map(|(c, _)| c.min_size(dir, min))
                .max()
                .unwrap_or(0),
        }
    }

    /// Largest number of windows arranged along `dir` (Emacs's
    /// `window-combinations`).
    fn combinations(&self, dir: Dir) -> u16 {
        match self {
            Node::Leaf(_) => 1,
            Node::Split { dir: d, children } if *d == dir => {
                children.iter().map(|(c, _)| c.combinations(dir)).sum()
            }
            Node::Split { children, .. } => children
                .iter()
                .map(|(c, _)| c.combinations(dir))
                .max()
                .unwrap_or(1),
        }
    }

    /// Resizes a subtree along `dir` to `new` cells, spreading the change
    /// over children in proportion to their sizes. Windows that can't all
    /// keep their minimum sizes get the safe ones instead, as when
    /// Emacs's `resize_frame_windows` tries again; where those don't fit
    /// either, the windows reach past the frame's edge, and redisplay
    /// shows what fits.
    fn resize(&mut self, dir: Dir, old: u16, new: u16, min: MinSize) {
        let min = if self.min_size(dir, min) > new {
            MinSize::SAFE
        } else {
            min
        };
        let Node::Split { dir: d, children } = self else {
            return;
        };
        if *d != dir {
            for (c, _) in children.iter_mut() {
                c.resize(dir, old, new, min);
            }
            return;
        }
        let olds: Vec<u16> = children.iter().map(|(_, s)| *s).collect();
        let sizes = distribute(&olds, new, |i| children[i].0.min_size(dir, min));
        for (i, (c, s)) in children.iter_mut().enumerate() {
            c.resize(dir, olds[i], sizes[i], min);
            *s = sizes[i];
        }
        let _ = old;
    }

    /// Shrinks vertically from `old` to `new` by taking rows from the
    /// bottom-most windows first (down to their minimum height), as Emacs
    /// does when the echo area or minibuffer grows.
    fn shrink_from_bottom(&mut self, old: u16, new: u16, min: MinSize) {
        if new >= old {
            self.resize(Dir::Vertical, old, new, min);
            return;
        }
        let min = if self.min_size(Dir::Vertical, min) > new {
            MinSize::SAFE
        } else {
            min
        };
        let Node::Split { dir, children } = self else {
            return;
        };
        if *dir != Dir::Vertical {
            for (c, _) in children.iter_mut() {
                c.shrink_from_bottom(old, new, min);
            }
            return;
        }
        let mut remaining = old - new;
        for (c, s) in children.iter_mut().rev() {
            if remaining == 0 {
                break;
            }
            let floor = c.min_size(Dir::Vertical, min);
            let take = remaining.min(s.saturating_sub(floor));
            if take > 0 {
                let prev = *s;
                *s -= take;
                c.shrink_from_bottom(prev, *s, min);
                remaining -= take;
            }
        }
        if remaining > 0 {
            self.resize(Dir::Vertical, old - (old - new - remaining), new, min);
        }
    }
}

impl Node {
    /// Whether `other` has the same windows, split the same ways.
    fn same_shape(&self, other: &Node) -> bool {
        match (self, other) {
            (Node::Leaf(a), Node::Leaf(b)) => a == b,
            (
                Node::Split { dir, children },
                Node::Split {
                    dir: d2,
                    children: c2,
                },
            ) => {
                dir == d2
                    && children.len() == c2.len()
                    && children.iter().zip(c2).all(|(a, b)| a.0.same_shape(&b.0))
            }
            _ => false,
        }
    }
}

/// Distributes `total` cells over children with sizes `olds`
/// proportionally, respecting minimums, with rounding leftovers going to
/// the last children.
fn distribute(olds: &[u16], total: u16, min_of: impl Fn(usize) -> u16) -> Vec<u16> {
    let old_total: u32 = olds.iter().map(|&s| s as u32).sum::<u32>().max(1);
    let mut sizes: Vec<u16> = olds
        .iter()
        .enumerate()
        .map(|(i, &s)| ((s as u32 * total as u32) / old_total).max(min_of(i) as u32) as u16)
        .collect();
    let mut sum: i32 = sizes.iter().map(|&s| s as i32).sum();
    let mut i = sizes.len();
    while sum != total as i32 && !sizes.is_empty() {
        i = if i == 0 { sizes.len() - 1 } else { i - 1 };
        if sum < total as i32 {
            sizes[i] += 1;
            sum += 1;
        } else if sizes[i] > min_of(i) {
            sizes[i] -= 1;
            sum -= 1;
        } else if (0..sizes.len()).all(|j| sizes[j] <= min_of(j)) {
            break;
        }
    }
    sizes
}

impl WindowTree {
    pub fn new(root: WindowId, width: u16, height: u16) -> WindowTree {
        WindowTree {
            root: Node::Leaf(root),
            width,
            height,
            mini_saved: None,
        }
    }

    /// Windows in cyclic order (`window-list`).
    pub fn leaves(&self) -> Vec<WindowId> {
        let mut v = Vec::new();
        self.root.leaves_into(&mut v);
        v
    }

    pub fn is_single(&self) -> bool {
        matches!(self.root, Node::Leaf(_))
    }

    /// The rectangle of every window.
    pub fn rects(&self) -> Vec<(WindowId, Rect)> {
        let mut out = Vec::new();
        fn walk(n: &Node, r: Rect, out: &mut Vec<(WindowId, Rect)>) {
            match n {
                Node::Leaf(w) => out.push((*w, r)),
                Node::Split { dir, children } => {
                    let mut off = 0;
                    for (c, s) in children {
                        let cr = match dir {
                            Dir::Vertical => Rect {
                                x: r.x,
                                y: r.y + off,
                                w: r.w,
                                h: *s,
                            },
                            Dir::Horizontal => Rect {
                                x: r.x + off,
                                y: r.y,
                                w: *s,
                                h: r.h,
                            },
                        };
                        walk(c, cr, out);
                        off += s;
                    }
                }
            }
        }
        walk(
            &self.root,
            Rect {
                x: 0,
                y: 0,
                w: self.width,
                h: self.height,
            },
            &mut out,
        );
        out
    }

    pub fn rect(&self, w: WindowId) -> Option<Rect> {
        self.rects()
            .into_iter()
            .find(|(x, _)| *x == w)
            .map(|(_, r)| r)
    }

    /// Path from the root to the node holding `w`, as child indices.
    fn path_to(&self, w: WindowId) -> Option<Vec<usize>> {
        fn walk(n: &Node, w: WindowId, path: &mut Vec<usize>) -> bool {
            match n {
                Node::Leaf(x) => *x == w,
                Node::Split { children, .. } => {
                    for (i, (c, _)) in children.iter().enumerate() {
                        path.push(i);
                        if walk(c, w, path) {
                            return true;
                        }
                        path.pop();
                    }
                    false
                }
            }
        }
        let mut path = Vec::new();
        walk(&self.root, w, &mut path).then_some(path)
    }

    fn node_at_mut(&mut self, path: &[usize]) -> &mut Node {
        let mut n = &mut self.root;
        for &i in path {
            let Node::Split { children, .. } = n else {
                unreachable!("bad path")
            };
            n = &mut children[i].0;
        }
        n
    }

    fn node_at(&self, path: &[usize]) -> &Node {
        let mut n = &self.root;
        for &i in path {
            let Node::Split { children, .. } = n else {
                unreachable!("bad path")
            };
            n = &children[i].0;
        }
        n
    }

    /// The size of the node at `path` along `dir`.
    fn size_at(&self, path: &[usize], dir: Dir) -> u16 {
        if let Some((&last, parent)) = path.split_last() {
            if let Node::Split { dir: d, children } = self.node_at(parent)
                && *d == dir
            {
                return children[last].1;
            }
            return self.size_at(parent, dir);
        }
        match dir {
            Dir::Vertical => self.height,
            Dir::Horizontal => self.width,
        }
    }

    /// Splits `w`, putting `new` below or to the right of it. `new_size` is
    /// the new window's size, or `None` for half (rounded down).
    /// Returns whether the split created a new internal window.
    pub fn split(
        &mut self,
        w: WindowId,
        dir: Dir,
        new: WindowId,
        new_size: Option<u16>,
        min: MinSize,
    ) -> Result<bool, WindowError> {
        self.mini_saved = None;
        let path = self.path_to(w).ok_or(WindowError::TooSmallToSplit)?;
        let old = self.size_at(&path, dir);
        let min_one = match dir {
            Dir::Vertical => min.height,
            Dir::Horizontal => min.width,
        };
        let new_size = new_size.unwrap_or(old / 2);
        if new_size < min_one || old < new_size + min_one {
            return Err(WindowError::TooSmallToSplit);
        }
        // The window's own subtree must also fit in the smaller size,
        // but `w` is a leaf, so its minimum is `min_one`.
        if let Some((&last, parent)) = path.split_last()
            && let Node::Split { dir: d, children } = self.node_at_mut(parent)
            && *d == dir
        {
            children[last].1 = old - new_size;
            children.insert(last + 1, (Node::Leaf(new), new_size));
            return Ok(false);
        }
        let node = self.node_at_mut(&path);
        *node = Node::Split {
            dir,
            children: vec![(Node::Leaf(w), old - new_size), (Node::Leaf(new), new_size)],
        };
        Ok(true)
    }

    /// Deletes `w`, giving its space to the sibling before it, or else the
    /// one after it.
    pub fn delete(&mut self, w: WindowId, min: MinSize) -> Result<(), WindowError> {
        self.mini_saved = None;
        let path = self.path_to(w).ok_or(WindowError::OnlyWindow)?;
        let Some((&last, parent_path)) = path.split_last() else {
            return Err(WindowError::OnlyWindow);
        };
        let parent = self.node_at_mut(parent_path);
        let Node::Split { dir, children } = parent else {
            unreachable!()
        };
        let dir = *dir;
        let (_, size) = children.remove(last);
        let sib = if last > 0 { last - 1 } else { 0 };
        let old = children[sib].1;
        children[sib].1 += size;
        children[sib].0.resize(dir, old, old + size, min);
        if children.len() == 1 {
            let (only, _) = children.pop().unwrap();
            *parent = only;
            self.merge_same_direction(parent_path.to_vec());
        }
        Ok(())
    }

    /// After a split node collapsed into its only child at `path`, splice
    /// that child into the grandparent if they split the same way.
    fn merge_same_direction(&mut self, path: Vec<usize>) {
        let Some((&idx, gp_path)) = path.split_last() else {
            return;
        };
        let child = self.node_at(&path).clone();
        let Node::Split {
            dir: cdir,
            children: cch,
        } = child
        else {
            return;
        };
        let gp = self.node_at_mut(gp_path);
        if let Node::Split {
            dir: gdir,
            children: gch,
        } = gp
            && *gdir == cdir
        {
            gch.remove(idx);
            for (k, c) in cch.into_iter().enumerate() {
                gch.insert(idx + k, c);
            }
        }
    }

    /// Makes `w` the only window.
    pub fn delete_others(&mut self, w: WindowId) {
        self.mini_saved = None;
        self.root = Node::Leaf(w);
    }

    /// The parent split of `w` in direction `dir`: the path of the split
    /// and the index of the child containing `w`.
    fn combination_of(&self, w: WindowId, dir: Dir) -> Option<(Vec<usize>, usize)> {
        let path = self.path_to(w)?;
        for k in (0..path.len()).rev() {
            if let Node::Split { dir: d, .. } = self.node_at(&path[..k])
                && *d == dir
            {
                return Some((path[..k].to_vec(), path[k]));
            }
        }
        None
    }

    /// How much `w` can grow (positive) or shrink (negative) along `dir`.
    pub fn max_delta(&self, w: WindowId, dir: Dir, min: MinSize) -> (i32, i32) {
        let Some((sp, idx)) = self.combination_of(w, dir) else {
            return (0, 0);
        };
        let Node::Split { children, .. } = self.node_at(&sp) else {
            unreachable!()
        };
        let grow: i32 = children
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != idx)
            .map(|(_, (c, s))| *s as i32 - c.min_size(dir, min) as i32)
            .sum();
        let shrink = children[idx].1 as i32 - children[idx].0.min_size(dir, min) as i32;
        (grow.max(0), shrink.max(0))
    }

    /// Grows `w` by `delta` cells along `dir` (shrinks if negative), taking
    /// space from the following siblings first, then the preceding ones.
    pub fn resize(
        &mut self,
        w: WindowId,
        dir: Dir,
        delta: i32,
        min: MinSize,
    ) -> Result<(), WindowError> {
        self.mini_saved = None;
        if delta == 0 {
            return Ok(());
        }
        let (sp, idx) = self
            .combination_of(w, dir)
            .ok_or(WindowError::CannotResize)?;
        let (grow, shrink) = self.max_delta(w, dir, min);
        if delta > grow || -delta > shrink {
            return Err(WindowError::CannotResize);
        }
        let Node::Split { children, .. } = self.node_at_mut(&sp) else {
            unreachable!()
        };
        let order: Vec<usize> = ((idx + 1)..children.len()).chain((0..idx).rev()).collect();
        let mut remaining = delta;
        if delta > 0 {
            for j in order {
                if remaining == 0 {
                    break;
                }
                let avail = children[j].1 as i32 - children[j].0.min_size(dir, min) as i32;
                let take = avail.min(remaining).max(0);
                if take > 0 {
                    let old = children[j].1;
                    children[j].1 -= take as u16;
                    let new = children[j].1;
                    children[j].0.resize(dir, old, new, min);
                    remaining -= take;
                }
            }
        } else {
            // Give the space to the next sibling, else the previous one.
            let j = order[0];
            let old = children[j].1;
            children[j].1 = (old as i32 - delta) as u16;
            let new = children[j].1;
            children[j].0.resize(dir, old, new, min);
            remaining = 0;
        }
        let old = children[idx].1;
        children[idx].1 = (old as i32 + delta - remaining) as u16;
        let new = children[idx].1;
        children[idx].0.resize(dir, old, new, min);
        Ok(())
    }

    /// Makes windows the same size, recursively (`balance-windows`).
    pub fn balance(&mut self, min: MinSize) {
        self.mini_saved = None;
        fn walk(n: &mut Node, min: MinSize) {
            if let Node::Split { dir, children } = n {
                let dir = *dir;
                let total: u16 = children.iter().map(|(_, s)| *s).sum();
                let weights: Vec<u16> = children.iter().map(|(c, _)| c.combinations(dir)).collect();
                let wsum: u16 = weights.iter().sum::<u16>().max(1);
                let mut sizes: Vec<u16> = weights.iter().map(|w| total * w / wsum).collect();
                let mut rest = total - sizes.iter().sum::<u16>();
                let mut i = 0;
                let n = sizes.len();
                while rest > 0 {
                    sizes[i % n] += 1;
                    rest -= 1;
                    i += 1;
                }
                for (k, (c, s)) in children.iter_mut().enumerate() {
                    let old = *s;
                    *s = sizes[k];
                    c.resize(dir, old, sizes[k], min);
                    walk(c, min);
                }
            }
        }
        walk(&mut self.root, min);
    }

    /// Resizes the whole tree for a new frame size.
    pub fn set_size(&mut self, width: u16, height: u16, min: MinSize) {
        self.mini_saved = None;
        let (ow, oh) = (self.width, self.height);
        self.width = width;
        self.height = height;
        self.root.resize(Dir::Vertical, oh, height, min);
        self.root.resize(Dir::Horizontal, ow, width, min);
        if let Node::Split { .. } = self.root {
            // Top-level sizes along the root's direction were handled by
            // `resize`; nothing else to do.
        }
    }

    /// Changes the height to `height` where the echo area grows or shrinks
    /// (`resize-mini-windows`). Growing, it shares the rows out by size,
    /// remembering the layout; shrinking, it gives the windows back the
    /// sizes they had, scaled to the height, as Emacs gives windows their
    /// normal sizes back, or shares the rows out by size if the layout
    /// has changed since.
    pub fn set_height_for_echo_area(&mut self, height: u16, min: MinSize) {
        let old = self.height;
        if height < old {
            if self.mini_saved.is_none() {
                self.mini_saved = Some((old, self.root.clone()));
            }
            self.height = height;
            self.root.shrink_from_bottom(old, height, min);
            return;
        }
        match self.mini_saved.take() {
            Some((saved_h, saved)) if saved.same_shape(&self.root) => {
                self.root = saved;
                self.height = height;
                if height < saved_h {
                    self.root.shrink_from_bottom(saved_h, height, min);
                    self.mini_saved = Some((saved_h, self.root.clone()));
                } else {
                    self.root.resize(Dir::Vertical, saved_h, height, min);
                }
            }
            _ => {
                self.height = height;
                self.root.resize(Dir::Vertical, old, height, min);
            }
        }
    }

    /// True if `w` has a window directly to its right.
    pub fn has_right_neighbor(&self, w: WindowId) -> bool {
        self.rect(w).is_some_and(|r| r.x + r.w < self.width)
    }

    pub fn contains(&self, w: WindowId) -> bool {
        self.root.contains(w)
    }

    /// Whether `w` spans the full frame width.
    pub fn is_full_width(&self, w: WindowId) -> bool {
        self.rect(w).is_some_and(|r| r.x == 0 && r.w == self.width)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slotmap::SlotMap;

    fn ids(n: usize) -> Vec<WindowId> {
        let mut m: SlotMap<WindowId, ()> = SlotMap::with_key();
        (0..n).map(|_| m.insert(())).collect()
    }

    #[test]
    fn echo_area_rows_come_back_to_the_windows_they_left() {
        let w = ids(3);
        let min = MinSize::default();
        let mut t = WindowTree::new(w[0], 80, 23);
        t.split(w[0], Dir::Vertical, w[1], None, min).unwrap();
        let heights = |t: &WindowTree| t.rects().iter().map(|r| r.1.h).collect::<Vec<_>>();
        assert_eq!(heights(&t), [12, 11]);
        // Taken from the bottom-most window first, then given back as they
        // were when the echo area returns to its normal height.
        t.set_height_for_echo_area(22, min);
        assert_eq!(heights(&t), [12, 10]);
        t.set_height_for_echo_area(23, min);
        assert_eq!(heights(&t), [12, 11]);
        // A split while the echo area is tall is the new layout.
        t.set_height_for_echo_area(21, min);
        t.split(w[1], Dir::Vertical, w[2], None, min).unwrap();
        t.set_height_for_echo_area(23, min);
        assert_eq!(heights(&t).iter().sum::<u16>(), 23);
        assert!(t.mini_saved.is_none());
    }

    #[test]
    fn split_and_delete() {
        let w = ids(4);
        let min = MinSize::default();
        let mut t = WindowTree::new(w[0], 80, 23);
        t.split(w[0], Dir::Vertical, w[1], None, min).unwrap();
        let r = t.rects();
        assert_eq!(
            r[0].1,
            Rect {
                x: 0,
                y: 0,
                w: 80,
                h: 12
            }
        );
        assert_eq!(
            r[1].1,
            Rect {
                x: 0,
                y: 12,
                w: 80,
                h: 11
            }
        );
        t.split(w[1], Dir::Horizontal, w[2], None, min).unwrap();
        assert_eq!(
            t.rect(w[2]),
            Some(Rect {
                x: 40,
                y: 12,
                w: 40,
                h: 11
            })
        );
        assert!(t.has_right_neighbor(w[1]));
        t.split(w[0], Dir::Vertical, w[3], None, min).unwrap();
        assert_eq!(t.leaves(), vec![w[0], w[3], w[1], w[2]]);
        t.delete(w[3], min).unwrap();
        assert_eq!(
            t.rect(w[0]),
            Some(Rect {
                x: 0,
                y: 0,
                w: 80,
                h: 12
            })
        );
        t.delete(w[1], min).unwrap();
        assert_eq!(
            t.rect(w[2]),
            Some(Rect {
                x: 0,
                y: 12,
                w: 80,
                h: 11
            })
        );
        t.delete(w[2], min).unwrap();
        assert!(t.is_single());
        assert_eq!(t.delete(w[0], min), Err(WindowError::OnlyWindow));
    }

    #[test]
    fn too_small() {
        let w = ids(3);
        let min = MinSize::default();
        let mut t = WindowTree::new(w[0], 80, 7);
        assert_eq!(
            t.split(w[0], Dir::Vertical, w[1], None, min),
            Err(WindowError::TooSmallToSplit)
        );
        let mut t = WindowTree::new(w[0], 19, 23);
        assert_eq!(
            t.split(w[0], Dir::Horizontal, w[1], None, min),
            Err(WindowError::TooSmallToSplit)
        );
    }

    #[test]
    fn a_small_frame_takes_windows_below_their_minimum() {
        let w = ids(3);
        let min = MinSize::default();
        let mut t = WindowTree::new(w[0], 80, 23);
        t.split(w[0], Dir::Vertical, w[1], None, min).unwrap();
        t.split(w[1], Dir::Horizontal, w[2], None, min).unwrap();
        let sizes = |t: &WindowTree| t.rects().iter().map(|r| (r.1.w, r.1.h)).collect::<Vec<_>>();
        // Room for the minimums: nothing goes below them.
        t.set_size(20, 8, min);
        assert_eq!(sizes(&t), [(20, 4), (10, 4), (10, 4)]);
        // Room for the safe ones only.
        t.set_size(7, 5, min);
        assert_eq!(sizes(&t), [(7, 2), (3, 3), (4, 3)]);
        // Room for neither: the windows reach past the frame.
        t.set_size(3, 1, min);
        assert_eq!(sizes(&t), [(3, 1), (2, 1), (2, 1)]);
        // And they come back.
        t.set_size(80, 23, min);
        assert_eq!(sizes(&t), [(80, 11), (40, 12), (40, 12)]);
    }

    #[test]
    fn resize_and_balance() {
        let w = ids(3);
        let min = MinSize::default();
        let mut t = WindowTree::new(w[0], 80, 23);
        t.split(w[0], Dir::Vertical, w[1], None, min).unwrap();
        t.split(w[1], Dir::Vertical, w[2], None, min).unwrap();
        t.resize(w[0], Dir::Vertical, 1, min).unwrap();
        assert_eq!(t.rect(w[0]).unwrap().h, 13);
        assert_eq!(t.rect(w[1]).unwrap().h, 5);
        t.balance(min);
        let hs: Vec<u16> = t.rects().iter().map(|(_, r)| r.h).collect();
        assert_eq!(hs.iter().sum::<u16>(), 23);
        assert!(hs.iter().all(|&h| h == 7 || h == 8));
        assert_eq!(
            t.resize(w[0], Dir::Horizontal, 1, min),
            Err(WindowError::CannotResize)
        );
    }
}
