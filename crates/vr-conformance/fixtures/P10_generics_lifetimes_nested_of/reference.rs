fn longest<'a, T>(first: &'a T, second: &'a T) -> &'a T
where
    T: PartialOrd,
    T: 'a,
{
    if first >= second {
        return first;
    } else {
        return second;
    }
}

fn unwrap_nested(v: Option<Result<i32, String>>) -> i32 {
    match v {
        Some(Ok(n)) => {
            return n;
        }
        Some(Err(_)) => {
            return -1;
        }
        None => {
            return 0;
        }
    }
}

fn main() {
    let top = longest(&14, &99);
    let a = unwrap_nested(Some(Ok(*top)));
    let b = unwrap_nested(Some(Err(String::from("e"))));
    let c = unwrap_nested(None);
    println!("{} {} {}", a, b, c);
}
