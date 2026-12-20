extern crate solution;

#[test]
fn test_is_passing() {
    assert!(solution::is_passing(solution::classify(90)));
    assert!(!solution::is_passing(solution::classify(10)));
}
