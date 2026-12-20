fn main() {
    let mut items: Vec<usize> = Vec::new();
    items.push(items.len());
    {
        let out = &mut items;
        out.push(out.len());
        out.push(out.len());
    }
    println!("{:?}", items);
}
