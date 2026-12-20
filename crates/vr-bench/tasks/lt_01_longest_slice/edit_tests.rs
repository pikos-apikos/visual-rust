extern crate solution;

#[test]
fn test_smallest() {
    assert_eq!(*solution::largest(&10, &25), 25);
    assert_eq!(*solution::smallest(&10, &25), 10);
}
