extern crate solution;

#[test]
fn test_sum_positive_squares() {
    assert_eq!(solution::sum_positive_squares(&[-3, 0, 2, 4]), 20);
}
