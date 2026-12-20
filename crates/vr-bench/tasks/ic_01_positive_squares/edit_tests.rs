extern crate solution;

#[test]
fn test_sum_squares_above() {
    assert_eq!(solution::sum_positive_squares(&[-3, 0, 2, 4]), 20);
    assert_eq!(solution::sum_squares_above(&[1, 2, 3, 4], 2), 25);
}
