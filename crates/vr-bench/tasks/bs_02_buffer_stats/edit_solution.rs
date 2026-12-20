pub fn append_and_len(initial: Vec<i32>, extra: i32) -> (Vec<i32>, usize) {
    let mut buf: Vec<i32> = initial;
    {
        let m = &mut buf;
        m.push(extra);
    }
    let mut len: usize = 0;
    {
        let view = &buf;
        len += view.len();
    }
    return (buf, len);
}

pub fn append_twice_len(initial: Vec<i32>, a: i32, b: i32) -> usize {
    let (mid, _) = append_and_len(initial, a);
    let (_, final_len) = append_and_len(mid, b);
    return final_len;
}
