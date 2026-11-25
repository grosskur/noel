//! Property tests for the text model (design §24.2). Run with
//! `PROPTEST_CASES=10000` for the phase 1 exit criterion.

use noel_text::{Insertion, Text, UndoError};
use proptest::prelude::*;

#[derive(Clone, Debug)]
enum Op {
    Insert { at: f64, text: String },
    Delete { at: f64, len: usize },
    Replace { at: f64, len: usize, text: String },
}

fn op() -> impl Strategy<Value = Op> {
    let text = "[a-cé\n\t🦀]{0,6}";
    prop_oneof![
        (0.0..=1.0, text).prop_map(|(at, text)| Op::Insert { at, text }),
        (0.0..=1.0, 0..8usize).prop_map(|(at, len)| Op::Delete { at, len }),
        (0.0..=1.0, 0..8usize, text).prop_map(|(at, len, text)| Op::Replace { at, len, text }),
    ]
}

/// A character boundary of `s` near fraction `at` of its length.
fn boundary(s: &str, at: f64) -> usize {
    let mut p = (s.len() as f64 * at) as usize;
    while !s.is_char_boundary(p) {
        p -= 1;
    }
    p
}

/// End of a range starting at `start` covering up to `len` characters.
fn range_end(s: &str, start: usize, len: usize) -> usize {
    s[start..]
        .char_indices()
        .nth(len)
        .map_or(s.len(), |(i, _)| start + i)
}

fn apply(t: &mut Text, model: &mut String, op: &Op) {
    let (range, new) = match op {
        Op::Insert { at, text } => {
            let p = boundary(model, *at);
            (p..p, text.as_str())
        }
        Op::Delete { at, len } => {
            let p = boundary(model, *at);
            (p..range_end(model, p, *len), "")
        }
        Op::Replace { at, len, text } => {
            let p = boundary(model, *at);
            (p..range_end(model, p, *len), text.as_str())
        }
    };
    t.replace(range.clone(), new).unwrap();
    model.replace_range(range, new);
}

/// One command as the command loop runs it: a boundary, then edits.
fn command(t: &mut Text, f: impl FnOnce(&mut Text)) {
    t.undo_boundary();
    t.set_point_before_command(Some(t.point()));
    f(t);
}

proptest! {
    #[test]
    fn agrees_with_string_model(init in "[a-z\n]{0,40}", ops in prop::collection::vec(op(), 0..40)) {
        let mut t = Text::from_str(&init);
        let mut model = init.clone();
        for op in &ops {
            apply(&mut t, &mut model, op);
            prop_assert_eq!(t.to_string_lossless(), model.clone());
        }
        prop_assert_eq!(t.line_count(), model.split('\n').count());
        prop_assert_eq!(t.char_count(), model.chars().count());
        let mut line_start = 0;
        for (i, line) in model.split('\n').enumerate() {
            prop_assert_eq!(t.line_start(i), line_start);
            prop_assert_eq!(t.line_end(i), line_start + line.len());
            line_start += line.len() + 1;
        }
        for (i, (b, _)) in model.char_indices().enumerate() {
            prop_assert_eq!(t.char_index(b), i);
            prop_assert_eq!(t.pos_of_char_index(i), b);
        }
    }

    #[test]
    fn markers_stay_ordered_and_in_bounds(
        init in "[a-zé]{0,30}",
        fracs in prop::collection::vec(0.0..=1.0f64, 1..12),
        ops in prop::collection::vec(op(), 0..30),
    ) {
        let mut t = Text::from_str(&init);
        let mut model = init.clone();
        let mut ps: Vec<usize> = fracs.iter().map(|f| boundary(&init, *f)).collect();
        ps.sort();
        let before: Vec<_> = ps.iter().map(|&p| t.add_marker(p, Insertion::StayBefore)).collect();
        let advance: Vec<_> = ps.iter().map(|&p| t.add_marker(p, Insertion::Advance)).collect();
        for op in &ops {
            apply(&mut t, &mut model, op);
            for set in [&before, &advance] {
                let pos: Vec<usize> = set.iter().map(|&m| t.marker_pos(m)).collect();
                prop_assert!(pos.windows(2).all(|w| w[0] <= w[1]), "unordered {:?}", pos);
                for p in pos {
                    prop_assert!(p <= model.len() && model.is_char_boundary(p));
                }
            }
            for (b, a) in before.iter().zip(&advance) {
                prop_assert!(t.marker_pos(*b) <= t.marker_pos(*a));
            }
        }
    }

    #[test]
    fn undoing_everything_restores_original(
        init in "[a-z\n]{0,30}",
        cmds in prop::collection::vec(prop::collection::vec(op(), 1..4), 0..20),
        points in prop::collection::vec(0.0..=1.0f64, 20),
    ) {
        let mut t = Text::from_str(&init);
        let mut model = init.clone();
        for (cmd, pt) in cmds.iter().zip(&points) {
            t.set_point(boundary(&model, *pt));
            command(&mut t, |t| {
                for op in cmd {
                    apply(t, &mut model, op);
                }
            });
        }
        let mut continuing = false;
        loop {
            let mut result = Ok(());
            command(&mut t, |t| result = t.undo(continuing, 1, None).map(|_| ()));
            match result {
                Ok(()) => continuing = true,
                Err(f) => {
                    prop_assert_eq!(f.error, UndoError::NoFurtherUndo);
                    break;
                }
            }
        }
        prop_assert_eq!(t.to_string_lossless(), init);
        prop_assert!(!t.is_modified());
    }

    #[test]
    fn undo_redo_round_trips(
        init in "[a-z\n]{0,30}",
        cmds in prop::collection::vec(prop::collection::vec(op(), 1..4), 1..10),
        k in 1..5usize,
    ) {
        let mut t = Text::from_str(&init);
        let mut model = init.clone();
        for cmd in &cmds {
            command(&mut t, |t| {
                // Make sure every command changes something, so it is one
                // undo group.
                apply(t, &mut model, &Op::Insert { at: 0.0, text: "z".into() });
                for op in cmd {
                    apply(t, &mut model, op);
                }
            });
        }
        let edited = t.to_string_lossless();
        let k = k.min(cmds.len());
        // Undo k groups.
        for i in 0..k {
            command(&mut t, |t| { t.undo(i > 0, 1, None).unwrap(); });
        }
        let undone = t.to_string_lossless();
        // undo-redo brings the edits back...
        for _ in 0..k {
            command(&mut t, |t| { t.undo_redo(1).unwrap(); });
        }
        prop_assert_eq!(t.to_string_lossless(), edited.clone());
        // ...and undoing again returns to the undone state.
        for i in 0..k {
            command(&mut t, |t| { t.undo(i > 0, 1, None).unwrap(); });
        }
        prop_assert_eq!(t.to_string_lossless(), undone.clone());
        // Breaking the chain and undoing the undos also redoes.
        command(&mut t, |t| t.set_point(0));
        for i in 0..k {
            command(&mut t, |t| { t.undo(i > 0, 1, None).unwrap(); });
        }
        prop_assert_eq!(t.to_string_lossless(), edited);
    }

    #[test]
    fn undo_in_region_never_panics_and_round_trips(
        init in "[a-zé\n]{0,30}",
        cmds in prop::collection::vec(prop::collection::vec(op(), 1..4), 1..12),
        reg_a in 0.0..=1.0f64,
        reg_b in 0.0..=1.0f64,
    ) {
        let mut t = Text::from_str(&init);
        let mut model = init.clone();
        for cmd in &cmds {
            command(&mut t, |t| {
                for op in cmd {
                    apply(t, &mut model, op);
                }
            });
        }
        let before_region_undo = t.to_string_lossless();
        let a = boundary(&before_region_undo, reg_a);
        let b = boundary(&before_region_undo, reg_b);
        let region = a.min(b)..a.max(b);
        let mut steps = 0usize;
        let mut continuing = false;
        while steps < 20 {
            let mut res = Ok(());
            command(&mut t, |t| {
                res = t.undo(continuing, 1, (!continuing).then(|| region.clone())).map(|_| ());
            });
            match res {
                Ok(()) => {
                    steps += 1;
                    continuing = true;
                }
                Err(_) => break,
            }
        }
        // Whole-buffer undo still restores the original text after any region undos.
        command(&mut t, |t| t.set_point(0));
        let mut whole_cont = false;
        for _ in 0..200 {
            let mut done = false;
            command(&mut t, |t| {
                if t.undo(whole_cont, 1, None).is_err() {
                    done = true;
                }
            });
            if done {
                break;
            }
            whole_cont = true;
        }
        prop_assert_eq!(t.to_string_lossless(), init);
    }
}
