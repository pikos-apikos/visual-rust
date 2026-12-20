extern crate solution;
use solution::Container;

#[test]
fn test_container_count() {
    let mut list = solution::List { items: vec![10, 20, 30] };
    assert_eq!(list.count(), 3);
    assert_eq!(list.pop(), Some(30));
    assert_eq!(list.count(), 2);
}
