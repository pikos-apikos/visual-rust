extern crate solution;
use solution::Container;

#[test]
fn test_container_pop() {
    let mut list = solution::List { items: vec![1, 2] };
    assert_eq!(list.pop(), Some(2));
    assert_eq!(list.pop(), Some(1));
    assert_eq!(list.pop(), None);
}
