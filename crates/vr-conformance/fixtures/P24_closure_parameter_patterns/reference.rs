use std::cmp::Reverse;

pub fn lookup_alias(pairs: &[(&str, i32)], target: &str) -> i32 {
    return pairs
        .iter()
        .find(|(alias, _)| *alias == target)
        .map_or(0, |(_, val)| *val);
}

pub fn sum_pairs(pairs: &[(i32, i32)]) -> i32 {
    let a: i32 = pairs.iter().map(|&(x, y)| x + y).sum();
    let b: i32 = pairs.iter().map(|&x| x.0).sum();
    let c: i32 = pairs.iter().copied().map(|(x, y): (i32, i32)| x * y).sum();
    let mut d: i32 = 0;
    pairs.iter().copied().for_each(|(x, y)| {
        d += x + y;
    });
    let mut nums: [i32; 2] = [1, 2];
    let mut_ref_add = |&mut n: &mut i32| n + 1;
    let e: i32 = mut_ref_add(&mut nums[0]);
    let opt_ref = |x: Option<i32>, &y: &i32| x.unwrap_or(0) + y;
    let opt_tup = |x: Option<i32>, (p, q): (i32, i32)| x.unwrap_or(0) + p + q;
    let res_fn = |x: Result<i32, String>| x.unwrap_or(0);
    let res_tup_fn = |x: (Result<i32, String>, bool)| x.0.unwrap_or(0);
    let opt_str_tup = |x: (Option<i32>, String)| x.0.unwrap_or(0);
    let vec_bool_tup = |x: (Vec<i32>, bool)| x.0.len() as i32;
    let opt_rev = |x: Option<i32>, Reverse(y)| x.unwrap_or(0) + y;
    let g: i32 = upper_binding_sum(Some(2), 9);
    let f: i32 = opt_ref(Some(3), &nums[1]) + opt_tup(Some(1), (2, 3)) + res_fn(Ok(4)) + res_tup_fn((Ok(5), true)) + opt_str_tup((Some(6), String::new())) + vec_bool_tup((vec![1, 2], true)) + opt_rev(Some(1), Reverse(8)) + g;
    return a + b + c + d + e + f;
}

#[allow(non_snake_case)]
pub fn upper_binding_sum(a: Option<i32>, b: i32) -> i32 {
    let add_upper = |x: Option<i32>, Y| x.unwrap_or(0) + Y;
    return add_upper(a, b);
}

fn main() {
    let aliases: [(&str, i32); 2] = [("alpha", 7), ("beta", 11)];
    let pairs: [(i32, i32); 2] = [(2, 3), (4, 5)];
    let found = lookup_alias(&aliases, "beta");
    let total = sum_pairs(&pairs);
    println!("p24:{}:{}", found, total);
}
