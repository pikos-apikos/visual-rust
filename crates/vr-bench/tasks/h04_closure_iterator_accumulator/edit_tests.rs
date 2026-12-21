extern crate solution;

use solution::{
    make_capped_accumulator, make_weighted_accumulator, map_pairs, map_pairs_recover,
};

fn main() {
    assert_eq!(map_pairs(&[(2, 3)], |v| Ok(v + 1)), Ok(vec![(3, 4)]));
    let mut w = make_weighted_accumulator(0, 2);
    assert_eq!(w(3), 6);

    let recovered = map_pairs_recover(
        &[(1, -5), (-2, 4)],
        |v| {
            if v < 0 {
                Err(String::from("bad"))
            } else {
                Ok(v * 2)
            }
        },
        0,
    );
    assert_eq!(recovered, vec![(2, 0), (0, 8)]);

    let mut capped = make_capped_accumulator(5, 4, 15);
    assert_eq!(capped(2), 13);
    assert_eq!(capped(2), 15);
    assert_eq!(capped(-1), 11);

    let mut neg_cap = make_capped_accumulator(10, 1, -5);
    assert_eq!(neg_cap(3), 0);
}
