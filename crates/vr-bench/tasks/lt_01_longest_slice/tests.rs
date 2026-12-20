extern crate solution;

#[test]
fn test_largest() {
    assert_eq!(*solution::largest(&10, &25), 25);
    assert_eq!(*solution::largest(&"b", &"a"), "b");
}
