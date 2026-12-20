pub fn dangling<'a>(slot: &mut Option<&'a i32>) {
    let local: i32 = 42;
    *slot = Some(&local);
}
