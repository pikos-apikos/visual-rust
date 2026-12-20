fn add_pair(a: i64, b: usize) -> i64 {
    return a + b as i64;
}

fn main() {
    let b: u8 = 65;
    let wide: i64 = b as i64;
    let chained: usize = b as u32 as usize;
    let neg: i32 = -1 as i32;
    let sum: i64 = (b + 5) as i64;
    let cmp: bool = (b as i32) < 300;
    let res: i64 = add_pair(sum, chained);
    println!("{}:{}:{}:{}:{}:{}", wide, chained, neg, sum, cmp, res);
}
