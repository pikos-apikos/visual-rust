pub fn classify(x: i32) -> i32 {
    match x {
        0 => 10,
        1 => {
            let y = 20;
            y
        }
        2 => return 30,
        _ => 40,
    }
}

pub fn sign(x: i32) -> i32 {
    if x < 0 {
        -1
    } else if x == 0 {
        let zero = 0;
        zero
    } else {
        1
    }
}

fn main() {
    println!("p25:{}:{}:{}:{}", classify(0), classify(1), sign(-5), sign(0));
}
