//! Myers character edits for table realignment. Where several shortest
//! paths cross, point and mark expose which path was used. Search the
//! diagonals in descending old-minus-new order from *both* ends and keep
//! the edit boundaries, even inside a run of identical padding characters.

use std::ops::Range;

/// The meeting point of two shortest edit paths. Each frontier records
/// the farthest (old, new) offsets reached for each number of deletions,
/// measured from its own end. Equal prefixes and suffixes are already gone.
fn middle(old: &[char], new: &[char], budget: &mut usize) -> Option<(usize, usize)> {
    let (m, n) = (old.len(), new.len());
    let mut left = vec![Some((0, 0))];
    let mut right = left.clone();
    let mut next = Vec::new();
    for d in 1..=(m + n).div_ceil(2) {
        for back in [false, true] {
            let (here, there) = if back {
                (&mut right, &left)
            } else {
                (&mut left, &right)
            };
            *budget = budget.checked_sub(d + 1)?;
            next.resize(d + 1, None);
            // For paths to meet, deletions minus insertions over both
            // paths must equal m - n.
            let total = d + there.len() - 1;
            let deletions = (total + m)
                .checked_sub(n)
                .filter(|v| v % 2 == 0)
                .map(|v| v / 2);
            for i in 0..=d {
                let k = if back { i } else { d - i };
                let insert = here
                    .get(k)
                    .copied()
                    .flatten()
                    .filter(|&(_, y)| y < n)
                    .map(|(x, y)| (x, y + 1));
                let delete = k
                    .checked_sub(1)
                    .and_then(|j| here[j])
                    .filter(|&(x, _)| x < m)
                    .map(|(x, y)| (x + 1, y));
                next[k] = insert.max(delete);
                let Some((mut x, mut y)) = next[k] else {
                    continue;
                };
                while x < m && y < n {
                    let same = if back {
                        old[m - 1 - x] == new[n - 1 - y]
                    } else {
                        old[x] == new[y]
                    };
                    if !same {
                        break;
                    }
                    *budget = budget.checked_sub(1)?;
                    x += 1;
                    y += 1;
                }
                next[k] = Some((x, y));
                if let Some(remaining) = deletions.and_then(|v| v.checked_sub(k))
                    && let Some(Some((end, _))) = there.get(remaining)
                    && x + end >= m
                {
                    return Some(if back { (m - x, n - y) } else { (x, y) });
                }
            }
            std::mem::swap(here, &mut next);
        }
    }
    None
}

type Change = (Range<usize>, Range<usize>);

/// Character ranges to replace, from right to left. On a large rewrite
/// stop searching for matches and replace the remaining changed span.
pub(super) fn ranges(old: &[char], new: &[char]) -> Vec<Change> {
    let mut budget = 2_000_000;
    let mut todo = vec![(0..old.len(), 0..new.len())];
    let mut changes: Vec<Change> = Vec::new();
    while let Some((mut a, mut b)) = todo.pop() {
        while !a.is_empty() && !b.is_empty() && old[a.start] == new[b.start] {
            a.start += 1;
            b.start += 1;
        }
        while !a.is_empty() && !b.is_empty() && old[a.end - 1] == new[b.end - 1] {
            a.end -= 1;
            b.end -= 1;
        }
        if a.is_empty() && b.is_empty() {
            continue;
        }
        if !a.is_empty()
            && !b.is_empty()
            && let Some((x, y)) = middle(&old[a.clone()], &new[b.clone()], &mut budget)
            && (x, y) != (0, 0)
            && (x, y) != (a.len(), b.len())
        {
            let (p, q) = (a.start + x, b.start + y);
            todo.push((a.start..p, b.start..q));
            todo.push((p..a.end, q..b.end));
        } else if let Some((left, right)) = changes.last_mut()
            && a.end == left.start
            && b.end == right.start
        {
            left.start = a.start;
            right.start = b.start;
        } else {
            changes.push((a, b));
        }
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::ranges;

    #[test]
    fn changes_reconstruct_table_fragments_in_reverse_order() {
        for old in ["", "  ", "|茶|  |", "|:---|---:|", "tea|pie|cake"] {
            for new in ["", "|", "|  茶| tea |", "|:------|--:|", "cake|pie|tea"] {
                let mut text: Vec<_> = old.chars().collect();
                let target: Vec<_> = new.chars().collect();
                let mut limit = text.len();
                for (from, to) in ranges(&text, &target) {
                    assert!(from.end <= limit);
                    limit = from.start;
                    text.splice(from, target[to].iter().copied());
                }
                assert_eq!(text, target);
            }
        }
    }

    #[test]
    fn large_rewrite_keeps_the_unchanged_edges() {
        let old: Vec<_> = format!("|{}|", "a".repeat(2048)).chars().collect();
        let new: Vec<_> = format!("|{}|", "b".repeat(3072)).chars().collect();
        assert_eq!(ranges(&old, &new), [(1..2049, 1..3073)]);
    }
}
