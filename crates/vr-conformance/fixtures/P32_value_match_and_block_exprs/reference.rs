const SEED: i32 = {
    let a: i32 = 10;
    let b: i32 = 5;
    a + b
};

fn evaluate(x: i32, y: i32) -> i32 {
    let matched = match x {
        0 => 100,
        1 => {
            let scaled = y * 3;
            scaled + 1
        }
        _ => match y {
            0 => 7,
            _ => y + 2,
        },
    };

    let blocked = 'pick: {
        if matched > 50 {
            break 'pick matched;
        }
        let boosted = matched + SEED;
        boosted
    };

    let Some(final_val) = (match blocked {
        0 => None,
        v => Some(v),
    }) else {
        return -1;
    };

    return final_val;
}

fn main() {
    println!("{}", evaluate(0, 2));
    println!("{}", evaluate(1, 4));
    println!("{}", evaluate(2, 0));
    println!("{}", evaluate(2, 5));
}
