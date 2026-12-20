fn main() {
    let 漢字: &'static str = "café 漢字 😀";
    println!("chars={} bytes={}", 漢字.chars().count(), 漢字.len());
}
