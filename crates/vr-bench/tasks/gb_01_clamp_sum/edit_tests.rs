extern crate solution;

#[test]
fn test_clamp_sum_positive() {
    assert_eq!(solution::clamp_sum(&[-5, 3, 12, 7], 0, 10), 20);
    assert_eq!(solution::clamp_sum_positive(&[-10, 4, 20], 10), 14);
}
