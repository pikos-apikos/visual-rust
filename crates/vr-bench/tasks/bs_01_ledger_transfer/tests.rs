extern crate solution;

#[test]
fn test_apply_entries() {
    assert_eq!(solution::apply_entries(&[10, -3, 5]), vec![10, -3, 5]);
}
