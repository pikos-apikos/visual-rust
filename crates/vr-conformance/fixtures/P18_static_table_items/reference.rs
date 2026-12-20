static SMALL: [u8; 4] = [1, 2, 3, 4];
static TABLE: [u8; 6] = [10, 20, 30, 40, 50, 60];
static ZEROS: [u8; 4] = [0; 4];

fn main() {
    let s: usize = SMALL[3] as usize + TABLE[5] as usize + ZEROS[0] as usize;
    println!("{}", s);
}
