pub fn f() -> i32 {
    let x = 'blk: loop {
        break 'blk 1;
    };
    return x;
}
