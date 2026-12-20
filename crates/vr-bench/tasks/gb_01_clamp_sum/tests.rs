extern crate solution;

#[test]
fn test_clamp_sum() {
    assert_eq!(solution::clamp_sum(&[-5, 3, 12, 7], 0, 10), 20);
    assert_eq!(solution::clamp_sum(&[], 0, 10), 0);
}
