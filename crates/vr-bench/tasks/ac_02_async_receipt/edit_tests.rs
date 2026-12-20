extern crate solution;

use std::future::Future;
use std::pin::pin;
use std::task::{Context, Poll, Waker};

fn block_on<F: Future>(fut: F) -> F::Output {
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut pinned = pin!(fut);
    loop {
        if let Poll::Ready(val) = pinned.as_mut().poll(&mut cx) {
            return val;
        }
    }
}

#[test]
fn test_count_receipts() {
    assert_eq!(block_on(solution::count_receipts(&[5, 10, 15])), Ok(3));
    assert_eq!(
        block_on(solution::count_receipts(&[0])),
        Err(solution::TransferError { code: 1 })
    );
}
