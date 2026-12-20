fn validate(n: i32) -> Result<i32, String> {
    if n < 0 {
        return Err(String::from("neg"));
    }
    return Ok(n * 2);
}

fn accumulate(xs: &[i32]) -> Result<Vec<i32>, String> {
    let mut acc: Vec<i32> = Vec::new();
    for x in xs {
        {
            let out = &mut acc;
            let v = validate(*x)?;
            match v {
                0 => {
                    return Ok(acc);
                }
                _ => {
                    out.push(v);
                }
            }
        }
    }
    return Ok(acc);
}

fn main() {
    let a = vec![1, 2, 0, 5];
    let b = vec![1, -3];
    let r1 = accumulate(&a);
    let r2 = accumulate(&b);
    println!("{:?} {:?}", r1, r2);
}
