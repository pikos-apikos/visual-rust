extern crate solution;

use solution::{choose_larger_sum, sum_window, Window};

fn main() {
    let long_lived = vec![10_i64, 20, 30];
    {
        let short_lived = vec![5_i64, 15];
        let w = Window {
            primary: &long_lived,
            secondary: &short_lived,
        };
        assert_eq!(sum_window(&w), (60, 20));
        let chosen = choose_larger_sum(&long_lived, &short_lived);
        assert_eq!(chosen, &[10, 20, 30]);

        let bigger_short = vec![100_i64];
        assert_eq!(choose_larger_sum(&long_lived, &bigger_short), &[100]);

        // Tie prefers primary.
        let tied = vec![60_i64];
        assert_eq!(choose_larger_sum(&long_lived, &tied), &[10, 20, 30]);
    }
}
