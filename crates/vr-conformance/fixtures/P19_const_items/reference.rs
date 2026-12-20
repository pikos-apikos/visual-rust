pub const LIMIT: usize = 4;
const WEIGHTS: [i32; LIMIT] = [3, 5, 7, 11];
const PADDED: [i32; 3] = [2; 3];

fn main() {
    let total: i32 = WEIGHTS[0] + WEIGHTS[3] + PADDED[2];
    println!("{}:{}", LIMIT, total);
}
