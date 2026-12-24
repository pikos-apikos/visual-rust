fn counter_value() -> i32 {
    thread_local! {
        static COUNTER: std::cell::Cell<i32> = const { std::cell::Cell::new(7) };
    }
    return COUNTER.with(|c| c.get());
}

fn main() {
    println!("{}", counter_value());
}
