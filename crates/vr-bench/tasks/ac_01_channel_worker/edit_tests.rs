extern crate solution;

#[test]
fn test_bounded_worker() {
    assert_eq!(solution::sum_in_worker(vec![1, 2, 3]), 6);
    assert_eq!(solution::count_in_bounded_worker(vec![1, 2, 3, 4, 5]), 5);
}
