extern crate solution;

#[test]
fn test_sum_in_worker() {
    assert_eq!(solution::sum_in_worker(vec![10, 20, 12]), 42);
}
