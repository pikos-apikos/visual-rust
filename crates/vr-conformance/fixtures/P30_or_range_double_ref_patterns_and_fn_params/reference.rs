fn classify_byte(b: Option<u8>) -> i32 {
    match b {
        | Some(b'0'..=b'9') => {
            return 1;
        }
        Some(b'a'..=b'f' | b'A'..=b'F') => {
            return 2;
        }
        Some(0x0D | 0x0A) => {
            return 3;
        }
        _ => {
            return 0;
        }
    };
}

fn add_pair((a, b): (i32, i32), mut bonus: i32) -> i32 {
    bonus += a + b;
    return bonus;
}

fn count_matching(items: &[u8]) -> usize {
    return items.iter().filter(|&&b| b >= b'0' && b <= b'9').count();
}

fn main() {
    println!("{}", classify_byte(Some(b'5')));
    println!("{}", classify_byte(Some(b'E')));
    println!("{}", classify_byte(Some(0x0A)));
    println!("{}", add_pair((3, 4), 10));
    let data = [b'1', b'x', b'9'];
    let matched = count_matching(&data);
    println!("{}", matched);
}
