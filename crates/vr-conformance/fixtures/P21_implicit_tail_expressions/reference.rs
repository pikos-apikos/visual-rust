fn add_one(x: i32) -> i32 {
    let y: i32 = x + 1;
    y
}

fn explicit_return(x: i32) -> i32 {
    return x * 2
}

fn emit_sum(a: i32, b: i32) {
    println!("{}", a + b)
}

fn main() {
    let a: i32 = add_one(10);
    let b: i32 = explicit_return(5);
    emit_sum(a, b)
}
