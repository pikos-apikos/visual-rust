#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub account: usize,
    pub seq: u64,
    pub delta: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LedgerError {
    InvalidAccount,
    Overflow,
    NonMonotonicSequence,
    InvalidWindow,
}

pub fn replay(
    account_count: usize,
    initial: &[i64],
    entries: &[Entry],
) -> Result<Vec<i64>, LedgerError> {
    if initial.len() != account_count {
        return Err(LedgerError::InvalidAccount);
    }
    let mut balances: Vec<i64> = initial.to_vec();
    let mut prev_seq: Option<u64> = None;
    for entry in entries.iter().copied() {
        match prev_seq {
            Some(prev) => {
                if entry.seq <= prev {
                    return Err(LedgerError::NonMonotonicSequence);
                }
            }
            None => {}
        }
        prev_seq = Some(entry.seq);
        if entry.account >= account_count {
            return Err(LedgerError::InvalidAccount);
        }
        match balances[entry.account].checked_add(entry.delta) {
            Some(next) => {
                balances[entry.account] = next;
            }
            None => return Err(LedgerError::Overflow),
        }
    }
    return Ok(balances);
}

pub fn window_total(
    entries: &[Entry],
    account: usize,
    from_seq: u64,
    to_seq: u64,
) -> Result<i64, LedgerError> {
    if from_seq > to_seq {
        return Err(LedgerError::InvalidWindow);
    }
    let mut prev_seq: Option<u64> = None;
    let mut total: i64 = 0;
    for entry in entries.iter().copied() {
        match prev_seq {
            Some(prev) => {
                if entry.seq <= prev {
                    return Err(LedgerError::NonMonotonicSequence);
                }
            }
            None => {}
        }
        prev_seq = Some(entry.seq);
        if entry.account == account && entry.seq >= from_seq && entry.seq <= to_seq {
            match total.checked_add(entry.delta) {
                Some(next) => {
                    total = next;
                }
                None => return Err(LedgerError::Overflow),
            }
        }
    }
    return Ok(total);
}

pub fn window_total_exclusive(
    entries: &[Entry],
    account: usize,
    from_seq: u64,
    to_seq: u64,
) -> Result<i64, LedgerError> {
    if from_seq > to_seq {
        return Err(LedgerError::InvalidWindow);
    }
    let mut prev_seq: Option<u64> = None;
    let mut total: i64 = 0;
    for entry in entries.iter().copied() {
        match prev_seq {
            Some(prev) => {
                if entry.seq <= prev {
                    return Err(LedgerError::NonMonotonicSequence);
                }
            }
            None => {}
        }
        prev_seq = Some(entry.seq);
        if entry.account == account && entry.seq >= from_seq && entry.seq < to_seq {
            match total.checked_add(entry.delta) {
                Some(next) => {
                    total = next;
                }
                None => return Err(LedgerError::Overflow),
            }
        }
    }
    return Ok(total);
}
