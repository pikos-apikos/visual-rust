pub fn apply_entries(deltas: &[i64]) -> Vec<i64> {
    let mut ledger: Vec<i64> = Vec::new();
    for delta in deltas {
        {
            let out = &mut ledger;
            out.push(*delta);
        }
    }
    return ledger;
}

pub fn net_balance(deltas: &[i64]) -> i64 {
    let entries = apply_entries(deltas);
    let mut sum: i64 = 0;
    for e in entries {
        sum += e;
    }
    return sum;
}
