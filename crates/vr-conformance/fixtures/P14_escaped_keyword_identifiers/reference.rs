struct Span {
    start: usize,
    end: usize,
}

fn span_len(s: Span, r#match: usize) -> usize {
    let dim: usize = s.end - s.start;
    let sub: usize = dim + r#match;
    let using: usize = sub * 2;
    return using;
}

fn main() {
    let s = Span { start: 3, end: 11 };
    let total = span_len(s, 4);
    println!("{}", total);
}
