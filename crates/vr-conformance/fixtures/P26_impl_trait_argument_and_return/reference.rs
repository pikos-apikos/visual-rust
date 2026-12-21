pub fn apply_once(f: impl FnOnce(i32) -> i32 + Send + 'static, x: i32) -> i32 {
    return f(x);
}

pub fn make_adder(delta: i32) -> impl Fn(i32) -> i32 {
    return move |x| x + delta;
}

fn main() {
    let a = apply_once(|v| v * 3, 7);
    let add = make_adder(5);
    println!("p26:{}:{}", a, add(10));
}
