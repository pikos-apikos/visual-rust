Implement a monotonic-sequence ledger replay and inclusive sliding-window aggregator:

1. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub struct Entry`:
   - `pub account: usize`
   - `pub seq: u64`
   - `pub delta: i64`
2. Define `(derive Debug/Clone/Copy/PartialEq/Eq) pub enum LedgerError`:
   - `InvalidAccount`
   - `Overflow`
   - `NonMonotonicSequence`
   - `InvalidWindow`
3. Implement `pub fn replay(account_count: usize, initial: &[i64], entries: &[Entry]) -> Result<Vec<i64>, LedgerError>`:
   - If `initial.len() != account_count`, return `Err(LedgerError::InvalidAccount)`.
   - Track the last seen `seq` globally across `entries`; if any entry has `seq <= prev_seq`, return `Err(LedgerError::NonMonotonicSequence)` (strictly increasing sequence numbers).
   - If `entry.account >= account_count`, return `Err(LedgerError::InvalidAccount)`.
   - Apply `balances[entry.account].checked_add(entry.delta)`, returning `Err(LedgerError::Overflow)` on overflow.
   - Return `Ok(balances)`.
4. Implement `pub fn window_total(entries: &[Entry], account: usize, from_seq: u64, to_seq: u64) -> Result<i64, LedgerError>`:
   - If `from_seq > to_seq`, return `Err(LedgerError::InvalidWindow)`.
   - Verify strictly increasing `seq` across all `entries` (returning `NonMonotonicSequence` if violated).
   - Sum `entry.delta` (checked `i64` addition -> `Overflow`) for all entries where `entry.account == account && entry.seq >= from_seq && entry.seq <= to_seq` (inclusive `[from_seq, to_seq]`).
