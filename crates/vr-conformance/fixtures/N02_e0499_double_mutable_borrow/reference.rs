pub fn bad_double_mut() {
    let mut v: Vec<i32> = Vec::new();
    let m1 = &mut v;
    let m2 = &mut v;
    m1.push(1);
    m2.push(2);
}
