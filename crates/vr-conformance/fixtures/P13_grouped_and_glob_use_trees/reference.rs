use crate::toolkit::{math::{add, mul as product}, prelude::*};

pub fn run() -> i32 {
    let s: i32 = add(4, 5);
    let p: i32 = product(s, 2);
    return p + unit_bonus();
}
