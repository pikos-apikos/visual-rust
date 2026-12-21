extern crate solution;

use solution::{make_weighted_accumulator, map_pairs};

fn main() {
    let pairs = [(1, 2), (3, 4)];
    let ok = map_pairs(&pairs, |v| Ok(v * 10));
    assert_eq!(ok, Ok(vec![(10, 20), (30, 40)]));

    let err = map_pairs(&[(1, -2), (3, -4)], |v| {
        if v < 0 {
            Err(format!("neg:{v}"))
        } else {
            Ok(v + 1)
        }
    });
    assert_eq!(err, Err(String::from("neg:-2")));

    let mut acc = make_weighted_accumulator(10, 3);
    assert_eq!(acc(2), 16);
    assert_eq!(acc(-1), 13);
    assert_eq!(acc(5), 28);
}
