//! Module doc for omnibus fixture

/// Point struct doc
#[derive(Debug, PartialEq, Eq)]
struct Point {
    /// x coordinate
    x: i32,
    y: i32,
}

#[allow(async_fn_in_trait)]
/// Async trait doc
#[allow(dead_code)]
trait AsyncScorer {
    async fn score(&self, n: i32) -> i32;
}

impl AsyncScorer for Point {
    async fn score(&self, n: i32) -> i32 {
        return self.x + self.y + n;
    }
}

fn main() {
    let mut nums: Vec<i32> = Vec::new();
    for i in 1..=3 {
        {
            let out = &mut nums;
            out.push(i);
        }
    }
    let sum: i32 = nums.iter().copied().map(|n| n * 2).sum();
    let mut count: i32 = 0;
    nums.iter().for_each(|n| {
        if *n > 1 {
            count += 1;
        }
    });
    if (Point { x: 1, y: 2 } == Point { x: 1, y: 2 }) {
        println!("sum={} count={}", sum, count);
    }
}
