extern crate solution;

use solution::{choose_by_len, choose_larger_sum, sum_window, window_total, Window};

fn main() {
    let long_lived = vec![1_i64, 2, 3];
    {
        let short_same = vec![10_i64, 20, 30];
        let short_shorter = vec![99_i64];

        let w = Window {
            primary: &long_lived,
            secondary: &short_same,
        };
        assert_eq!(sum_window(&w), (6, 60));
        assert_eq!(window_total(&w), 66);
        assert_eq!(choose_larger_sum(&long_lived, &short_same), &[10, 20, 30]);

        // Tie in length prefers secondary.
        assert_eq!(choose_by_len(&long_lived, &short_same), &[10, 20, 30]);
        // Strictly longer primary wins.
        assert_eq!(choose_by_len(&long_lived, &short_shorter), &[1, 2, 3]);
    }
}
