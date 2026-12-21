extern crate solution;

use solution::{replay, window_total, window_total_exclusive, Entry, LedgerError};

fn main() {
    let entries = [
        Entry { account: 0, seq: 1, delta: 50 },
        Entry { account: 0, seq: 5, delta: 25 },
        Entry { account: 0, seq: 8, delta: -5 },
    ];
    assert_eq!(replay(1, &[0], &entries), Ok(vec![70]));
    assert_eq!(window_total(&entries, 0, 1, 5), Ok(75));
    assert_eq!(window_total_exclusive(&entries, 0, 1, 5), Ok(50));
    assert_eq!(window_total_exclusive(&entries, 0, 5, 5), Ok(0));
    assert_eq!(window_total_exclusive(&entries, 0, 6, 5), Err(LedgerError::InvalidWindow));

    // Monotonicity checked even when from_seq == to_seq.
    let bad_seq = [
        Entry { account: 0, seq: 5, delta: 1 },
        Entry { account: 0, seq: 4, delta: 1 },
    ];
    assert_eq!(
        window_total_exclusive(&bad_seq, 0, 2, 2),
        Err(LedgerError::NonMonotonicSequence)
    );
}
