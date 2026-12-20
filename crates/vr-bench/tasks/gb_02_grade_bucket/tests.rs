extern crate solution;

#[test]
fn test_classify() {
    assert_eq!(solution::classify(60), solution::Grade::Pass);
    assert_eq!(solution::classify(59), solution::Grade::Fail);
}
