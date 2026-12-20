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
fn test_collect_receipts() {
    let ok = block_on(solution::collect_receipts(&[10, 20]));
    assert_eq!(ok, Ok(vec![String::from("ok:10"), String::from("ok:20")]));
    let err = block_on(solution::collect_receipts(&[10, 0]));
    assert_eq!(err, Err(solution::TransferError { code: 1 }));
}
