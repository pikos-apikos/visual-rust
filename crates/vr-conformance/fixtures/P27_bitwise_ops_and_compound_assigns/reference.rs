fn is_zero(v: u32) -> bool {
    return v == 0;
}

fn compute(a: u32, b: u32) -> u32 {
    let mut acc: u32 = (a << 2) | (b & 0x0F) ^ 0x05;
    acc &= 0xFF;
    acc |= 0x100;
    acc ^= 0x0A;
    acc <<= 1;
    acc >>= 1;
    if !is_zero(acc) && (acc & 1) == (b & 1) || acc == 0 {
        return acc + (a >> 1);
    }
    return acc;
}

fn main() {
    println!("{}", compute(12, 9));
    println!("{}", compute(7, 3));
}
