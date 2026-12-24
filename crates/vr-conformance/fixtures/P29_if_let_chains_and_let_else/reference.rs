fn classify(a: Option<i32>, b: Option<i32>, flag: bool) -> i32 {
    let Some(base) = a else {
        return -1;
    };
    if flag && let Some(v) = b && v > 0 {
        return base + v;
    } else if let Some(v) = b {
        return base - v;
    } else {
        return base;
    }
}

fn pop_positive(items: &mut Vec<i32>) -> i32 {
    let mut sum: i32 = 0;
    while let Some(v) = items.pop() && v > 0 {
        sum += v;
    }
    return sum;
}

fn main() {
    println!("{}", classify(Some(10), Some(5), true));
    println!("{}", classify(Some(10), Some(-2), true));
    println!("{}", classify(None, Some(1), false));
    let mut v = vec![0, 3, 4];
    let sum = pop_positive(&mut v);
    println!("{}", sum);
}
