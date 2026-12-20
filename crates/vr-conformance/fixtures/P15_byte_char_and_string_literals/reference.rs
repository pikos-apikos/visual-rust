fn classify(b: u8) -> i32 {
    match b {
        b'x' => {
            return 1;
        }
        b'\n' => {
            return 2;
        }
        b'\x00' => {
            return 3;
        }
        _ => {
            return 0;
        }
    }
}

fn main() {
    let bytes = b"hi\n";
    let a = classify(b'x');
    let b = classify(b'\n');
    let c = classify(b'\x00');
    println!("{}:{}:{}:{}", a, b, c, bytes.len());
}
