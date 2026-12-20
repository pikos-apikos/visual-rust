extern crate solution;

#[test]
fn test_append_and_len() {
    let (v, n) = solution::append_and_len(vec![1, 2], 3);
    assert_eq!(v, vec![1, 2, 3]);
    assert_eq!(n, 3);
}
