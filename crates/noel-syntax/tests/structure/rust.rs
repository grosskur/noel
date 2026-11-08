use std::fmt;

/// A point.
#[derive(Debug)]
struct Point {
    x: i32,
    y: i32,
}

impl Point {
    // The origin.
    fn origin() -> Point {
        Point { x: 0, y: 0 }
    }

    pub fn sum(&self) -> i32 {
        let s = "(";
        let c = '{';
        self.x + self.y // ]
    }
}

fn main() {
    let v = vec![1, 2, 3];
    println!("{:?} {}", v, r"a)b");
    let w = [br"xy", b"z", b'c'];
}
