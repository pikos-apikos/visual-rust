struct View<'a> {
    data: &'a i32,
}

fn read_ref(x: &'_ i32) -> i32 {
    return *x;
}

fn bump_ref(x: &'_ mut i32) {
    *x += 5;
}

fn read_view(v: View<'_>) -> i32 {
    return *v.data;
}

fn main() {
    let mut n: i32 = 10;
    bump_ref(&mut n);
    let a: i32 = read_ref(&n);
    let v = View { data: &n };
    let b: i32 = read_view(v);
    println!("{}:{}", a, b);
}
