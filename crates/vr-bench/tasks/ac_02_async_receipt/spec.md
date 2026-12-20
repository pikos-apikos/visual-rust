Define `pub struct TransferError { pub code: u32 }` and async `collect_receipts(amounts: &[u64]) -> Result<Vec<String>, TransferError>` rejecting `0` with code `1`.
