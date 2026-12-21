extern crate solution;

use solution::Bag;

fn main() {
    let mut b: Bag<String> = Bag::new();
    assert_eq!(b.len(), 0);
    b.push(String::from("a"));
    b.push(String::from("bb"));
    b.push(String::from("ccc"));
    assert_eq!(b.len(), 3);
    assert_eq!(b.count_where(|s| s.len() >= 2), 2);

    let lengths = b.map_into(|s| s.len());
    assert_eq!(lengths, vec![1, 2, 3]);

    let mut b2: Bag<i32> = Bag::new();
    b2.push(10);
    b2.push(20);
    assert_eq!(b2.into_vec(), vec![10, 20]);
}
