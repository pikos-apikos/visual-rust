extern crate solution;

#[test]
fn test_net_balance() {
    assert_eq!(solution::net_balance(&[10, -3, 5]), 12);
}
