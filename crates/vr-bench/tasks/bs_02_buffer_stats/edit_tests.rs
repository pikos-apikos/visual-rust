extern crate solution;

#[test]
fn test_append_twice_len() {
    assert_eq!(solution::append_twice_len(vec![1], 2, 3), 3);
}
