fn classify(n: i32, out: &mut Vec<i32>) -> i32 {
    match n {
        0 => out.push(10),
        k if k > 0 => out.push(k * 2),
        _ => return -1,
    };
    return out.len() as i32;
}

fn main() {
    let mut out: Vec<i32> = Vec::new();
    let a: i32 = classify(0, &mut out);
    let b: i32 = classify(4, &mut out);
    let c: i32 = classify(-3, &mut out);
    println!("{}:{}:{}:{}:{}", a, b, c, out[0], out[1]);
}
