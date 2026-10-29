//! A sample for the Rust indentation rules. It is rustfmt-clean.

use std::collections::{
    BTreeMap, HashMap, HashSet, VecDeque, btree_map::Entry as BTreeEntry,
    hash_map::Entry as HashEntry,
};
use std::fmt;

/* A block comment
 * whose lines start with stars.
 */

/// A shape.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Circle { radius: f64 },
    Rectangle(f64, f64),
    Empty,
}

pub struct Registry<K, V>
where
    K: Ord + Clone,
    V: fmt::Debug,
{
    entries: BTreeMap<K, V>,
    #[allow(dead_code)]
    order: VecDeque<K>,
}

impl<K, V> Registry<K, V>
where
    K: Ord + Clone,
    V: fmt::Debug,
{
    pub fn new() -> Self {
        Registry {
            entries: BTreeMap::new(),
            order: VecDeque::new(),
        }
    }

    pub fn insert_if_absent_with_a_long_name(
        &mut self,
        key: K,
        value: V,
    ) -> Result<&mut V, String> {
        match self.entries.entry(key) {
            BTreeEntry::Vacant(e) => Ok(e.insert(value)),
            BTreeEntry::Occupied(e) => Err(format!("{:?} is already there", e.get())),
        }
    }
}

pub fn area(shape: &Shape) -> f64 {
    match shape {
        Shape::Circle { radius } => std::f64::consts::PI * radius * radius,
        Shape::Rectangle(w, h) if *w > 0.0 && *h > 0.0 => w * h,
        Shape::Rectangle(..) | Shape::Empty => {
            // Nothing to measure.
            0.0
        }
    }
}

fn long_conditions(a: u32, b: u32, names: &[&str]) -> bool {
    let first_condition_is_long = a > 100 && b > 100 && names.len() > 3;
    if first_condition_is_long
        && names
            .iter()
            .any(|name| name.starts_with("prefix") || name.ends_with("suffix"))
    {
        return true;
    }
    let total = names
        .iter()
        .map(|name| name.len())
        .filter(|len| *len > 2)
        .sum::<usize>();
    total > 10
}

fn chains(values: Vec<u32>) -> HashMap<u32, usize> {
    let set = HashSet::from([
        1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
    ]);
    let mut counts = HashMap::new();
    for v in values {
        match counts.entry(v) {
            HashEntry::Occupied(mut e) => {
                *e.get_mut() += 1;
            }
            HashEntry::Vacant(e) => {
                e.insert(usize::from(set.contains(&v)));
            }
        }
    }
    Registry::<u32, usize> {
        entries: BTreeMap::new(),
        order: VecDeque::new(),
    }
    .entries
    .into_iter()
    .chain(counts)
    .collect()
}

fn let_else(input: Option<&str>) -> usize {
    let Some(text) = input
        .map(|s| s.trim())
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    else {
        return 0;
    };
    let message = "a string
that spans lines";
    let raw = r#"a raw string
    keeps its lines"#;
    text.len() + message.len() + raw.len()
}

macro_rules! square {
    ($x:expr) => {
        $x * $x
    };
}

fn macros() -> Vec<u32> {
    assert!(
        matches!(Shape::Empty, Shape::Empty),
        "shapes should match: {}",
        square!(2)
    );
    vec![
        square!(1),
        square!(2),
        // A comment in a macro.
        square!(3),
    ]
}

async fn later(n: u32) -> u32 {
    n
}

async fn awaits() -> u32 {
    let total = later(1).await
        + later(2).await
        + later(3).await
        + later(4).await
        + later(5).await
        + later(6).await;
    let closure = |x: u32| -> u32 {
        let y = x + 1;
        y * 2
    };
    closure(total)
}

impl fmt::Display for Shape {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Shape").field("area", &area(self)).finish()
    }
}

#[derive(Clone, Copy)]
enum Direction {
    NorthNorthEastByEast,
    SouthSouthWestByWest,
    EastSouthEastBySouth,
    WestNorthWestByNorth,
}

fn diagonal(d: Direction) -> bool {
    match d {
        Direction::NorthNorthEastByEast
        | Direction::SouthSouthWestByWest
        | Direction::EastSouthEastBySouth => true,
        Direction::WestNorthWestByNorth => false,
    }
}

impl fmt::Display for Direction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Direction")
            .field("diagonal", &diagonal(*self))
            .field("name", &"direction")
            .finish()
    }
}
