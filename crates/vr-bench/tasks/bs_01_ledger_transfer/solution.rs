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
