fn pick_value(x: i32, opt: Option<i32>) -> i32 {
    let inline_val = if x > 0 { x * 2 } else { 0 };
    let block_val = if let Some(v) = opt {
        let scaled = v + 1;
        scaled * 2
    } else if x < 0 {
        return -99;
    } else {
        inline_val + 1
    };
    let combined = (if x > 0 { 10 } else { 20 }) + block_val;
    return combined;
}

fn run_with_callback(mut cb: impl FnMut(i32) -> bool) {
    let mut i: i32 = 0;
    while i < 5 {
        if !cb(i) {
            break;
        }
        i += 1;
    }
}

fn main() {
    println!("{}", pick_value(3, Some(4)));
    println!("{}", pick_value(3, None));
    println!("{}", pick_value(-1, None));
    let mut out: Vec<i32> = Vec::new();
    run_with_callback(|v| {
        out.push(v);
        v < 2
    });
    let doubled: Vec<i32> = out.iter().map(|&x| -> i32 {
        let y = x * 2;
        y
    }).collect();
    println!("{:?}", doubled);
}
