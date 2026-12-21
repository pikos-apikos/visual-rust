extern crate solution;

use solution::Bag;

fn main() {
    let mut b: Bag<i32> = Bag::new();
    assert_eq!(b.last(), None);
    b.push(-3);
    b.push(4);
    b.push(9);
    assert_eq!(b.last(), Some(&9));
    assert_eq!(b.count_where(|x| *x > 0), 2);

    let evens_doubled = b.map_filter_into(|x| {
        if x > 0 {
            Some(x * 2)
        } else {
            None
        }
    });
    assert_eq!(evens_doubled, vec![8, 18]);
}
