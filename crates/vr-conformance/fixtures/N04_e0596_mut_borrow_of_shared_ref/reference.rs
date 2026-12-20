pub fn bad_reborrow(x: &i32) {
    {
        let m = &mut *x;
        *m += 1;
    }
}
