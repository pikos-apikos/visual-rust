Add a half-open window aggregator while preserving `replay` and `window_total`:

- Implement `pub fn window_total_exclusive(entries: &[Entry], account: usize, from_seq: u64, to_seq: u64) -> Result<i64, LedgerError>`:
  - If `from_seq > to_seq`, return `Err(LedgerError::InvalidWindow)`.
  - Verify strictly increasing `seq` across all `entries` (returning `NonMonotonicSequence` if violated).
  - Sum `entry.delta` (checked `i64` addition -> `Overflow`) for all entries where `entry.account == account && entry.seq >= from_seq && entry.seq < to_seq` (half-open `[from_seq, to_seq)`). If `from_seq == to_seq`, return `Ok(0)` (after verifying sequence monotonicity).
