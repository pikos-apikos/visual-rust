fn shorten<'a, 'b>(x: &'a i32) -> &'b i32
where
    'a: 'b,
{
    return x;
}

fn main() {
    let mut value: i32 = 10;
    {
        let outer = &mut value;
        *outer += 5;
        {
            let inner = &mut *outer;
            *inner += 7;
        }
        *outer += 3;
    }
    let r = shorten(&value);
    println!("val={}", *r);
}
