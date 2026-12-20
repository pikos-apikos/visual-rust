extern crate solution;

#[test]
fn test_count_evens() {
    assert_eq!(solution::count_evens(&[1, 2, 3, 4, 6]), 3);
}
