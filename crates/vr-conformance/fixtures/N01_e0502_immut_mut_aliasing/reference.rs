pub fn bad_alias() {
    let mut v: Vec<i32> = Vec::new();
    let view = &v;
    v.push(1);
    let _ = view.len();
}
