extern crate solution;

#[test]
fn test_collect_evens() {
    assert_eq!(solution::count_evens(&[1, 2, 3, 4, 6]), 3);
    assert_eq!(solution::collect_evens(&[1, 2, 3, 4, 6]), vec![2, 4, 6]);
}
