type Callback = Box<dyn FnMut(i32) -> i32>;

fn format_display(d: &dyn std::fmt::Display) -> String {
    return format!("{}", d);
}

fn sum_items<T: Clone + Default, S: AsRef<str>>(
    prefix: S,
    items: impl IntoIterator<Item = i32>,
    seed: T,
) -> String {
    let _copy = seed.clone();
    let mut total = 0;
    for n in items {
        total += n;
    }
    return format!("{}:{}", prefix.as_ref(), total);
}

fn run_optional(cb: Option<&mut dyn FnMut(i32)>) {
    if let Some(f) = cb {
        f(10);
    }
}

fn main() {
    let mut boxed: Callback = Box::new(|x: i32| x * 2);
    let a = boxed(5);
    let mut acc = 0;
    let mut add = |n: i32| {
        acc += n;
    };
    run_optional(Some(&mut add));
    let disp = format_display(&a);
    let s = sum_items("sum", [1, 2, 3], 0i32);
    println!("{} {} {} {}", disp, a, acc, s);
}
