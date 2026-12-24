struct Config {
    width: i32,
    height: i32,
    scale: i32,
}

impl Config {
    fn defaults() -> Self {
        return Self { width: 80, height: 24, scale: 1 };
    }
}

fn compute(raw: &str, flag: bool) -> i32 {
    let parsed: i32;
    if flag {
        parsed = raw.parse::<i32>().unwrap_or(0);
    } else {
        parsed = 42;
    }

    let mut items = Vec::<i32>::new();
    items.push(parsed);
    items.push(std::mem::size_of::<u32>() as i32);
    let total: i32 = items.iter().copied().sum::<i32>();

    let base = Config::defaults();
    let updated = Config { width: total, ..base };
    let cloned = Config { ..updated };
    return cloned.width + cloned.height + cloned.scale;
}

fn main() {
    println!("{}", compute("123", true));
    println!("{}", compute("bad", true));
    println!("{}", compute("99", false));
}
