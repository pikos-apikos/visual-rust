#[derive(Debug, PartialEq, Eq)]
pub struct TransferError {
    pub code: u32,
}

async fn authorize_transfer(amount: u64) -> Result<String, TransferError> {
    if amount == 0 {
        return Err(TransferError { code: 1 });
    }
    return Ok(format!("ok:{}", amount));
}

pub async fn collect_receipts(amounts: &[u64]) -> Result<Vec<String>, TransferError> {
    let mut buffer: Vec<String> = Vec::new();
    for amount in amounts {
        let receipt = authorize_transfer(*amount).await?;
        {
            let out = &mut buffer;
            out.push(receipt);
        }
    }
    return Ok(buffer);
}

pub async fn count_receipts(amounts: &[u64]) -> Result<usize, TransferError> {
    let receipts = collect_receipts(amounts).await?;
    return Ok(receipts.len());
}
