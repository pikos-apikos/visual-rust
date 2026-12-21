extern crate solution;

use solution::{replay, window_total, Entry, LedgerError};

fn main() {
    let entries = [
        Entry { account: 0, seq: 1, delta: 50 },
        Entry { account: 1, seq: 2, delta: -10 },
        Entry { account: 0, seq: 5, delta: 25 },
        Entry { account: 0, seq: 8, delta: -5 },
    ];
    assert_eq!(replay(2, &[100, 20], &entries), Ok(vec![170, 10]));
    assert_eq!(window_total(&entries, 0, 1, 5), Ok(75));
    assert_eq!(window_total(&entries, 0, 5, 8), Ok(20));

    assert_eq!(replay(2, &[100], &entries), Err(LedgerError::InvalidAccount));
    assert_eq!(
        replay(1, &[0], &entries),
        Err(LedgerError::InvalidAccount)
    );
    assert_eq!(
        replay(2, &[0, 0], &[
            Entry { account: 0, seq: 5, delta: 1 },
            Entry { account: 0, seq: 5, delta: 1 },
        ]),
        Err(LedgerError::NonMonotonicSequence)
    );
    assert_eq!(
        window_total(&entries, 0, 9, 5),
        Err(LedgerError::InvalidWindow)
    );
    assert_eq!(
        replay(1, &[i64::MAX], &[Entry { account: 0, seq: 1, delta: 1 }]),
        Err(LedgerError::Overflow)
    );
}
