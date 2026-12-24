pub fn f() -> i32 {
    let x = 'blk: {
        break 'blk 1;
    };
    return x;
}
