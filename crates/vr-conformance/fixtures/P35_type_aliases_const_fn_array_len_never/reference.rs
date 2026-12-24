const BITS: usize = 2;
const BASE: usize = 3;

type IntPair = (i32, i32);

struct Counter {
    value: i32,
}

impl Counter {
    const fn new(v: i32) -> Self {
        return Self { value: v };
    }

    const fn noop() {}
}

const fn double_val(x: i32) -> i32 {
    return x + x;
}

fn diverge() -> ! {
    panic!("unreachable");
}

fn main() {
    let shifted: [u8; 1 << BITS] = [7; 1 << BITS];
    let added: [u8; BASE + 1] = [2; BASE + 1];
    let pair: IntPair = (Counter::new(double_val(3)).value, 99);
    let (first, ..) = pair;
    Counter::noop();
    if first < 0 {
        diverge();
    }
    println!("{} {} {}", shifted.len(), added.len(), first);
}
