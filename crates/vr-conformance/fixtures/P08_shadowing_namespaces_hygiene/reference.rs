#[derive(Debug)]
enum Kind {
    Alpha,
    Beta(i32),
}

fn main() {
    let x: i32 = 2;
    let x: i32 = x + 3;
    let vec: Vec<i32> = vec![x, x * 2];
    let kind = Kind::Beta(vec[1]);
    let mut payload: i32 = 0;
    match kind {
        Kind::Alpha => {
            payload += 1;
        }
        Kind::Beta(n) => {
            payload += n;
        }
    }
    let format: String = format!("{}:{}", payload, vec[0]);
    println!("{} {:?}", format, Kind::Alpha);
    std::mem::drop(format);
}
