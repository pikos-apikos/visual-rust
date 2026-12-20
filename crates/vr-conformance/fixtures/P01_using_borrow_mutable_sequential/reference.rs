fn main() {
    let mut values: Vec<i64> = Vec::new();
    {
        let w1 = &mut values;
        w1.push(10);
    }
    {
        let w2 = &mut values;
        w2.push(25);
    }
    {
        let view = &values;
        println!("len={} sum={}", view.len(), view[0] + view[1]);
    }
}
