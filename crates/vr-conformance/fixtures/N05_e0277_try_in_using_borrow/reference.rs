pub fn bad_try(x: Result<i32, i32>) -> i32 {
    let mut buf: Vec<i32> = Vec::new();
    {
        let out = &mut buf;
        let v = x?;
        out.push(v);
    }
    return 0;
}
