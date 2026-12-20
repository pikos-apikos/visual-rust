use std::future::Future;
use std::task::Context;
use std::task::Poll;
use std::task::Waker;

fn block_on<F>(fut: F) -> F::Output
where
    F: Future,
{
    let waker = Waker::noop();
    let mut cx = Context::from_waker(waker);
    let mut pinned = std::pin::pin!(fut);
    let mut polls: usize = 0;
    while polls < 1000 {
        match pinned.as_mut().poll(&mut cx) {
            Poll::Ready(val) => {
                return val;
            }
            Poll::Pending => {
                polls += 1;
            }
        }
    }
    panic!("future did not complete");
}

fn require_send<F>(fut: F) -> F
where
    F: Future + Send,
{
    return fut;
}

async fn step(x: i32) -> i32 {
    return x + 1;
}

async fn compute(base: &i32) -> i32 {
    let a = step(*base).await;
    let b = step(*base + a).await;
    return b;
}

fn main() {
    let seed: i32 = 10;
    let res = block_on(require_send(compute(&seed)));
    println!("async={}", res);
}
