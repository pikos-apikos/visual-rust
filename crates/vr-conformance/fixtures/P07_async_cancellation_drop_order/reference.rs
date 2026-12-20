use std::future::Future;
use std::task::Context;
use std::task::Poll;
use std::task::Waker;

struct DropTag {
    name: &'static str,
}

impl Drop for DropTag {
    fn drop(&mut self) {
        println!("tag:{}", self.name);
    }
}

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

async fn tracked(tag: DropTag) -> i32 {
    println!("polled:{}", tag.name);
    return 42;
}

fn main() {
    let unpolled = tracked(DropTag { name: "cancelled" });
    std::mem::drop(unpolled);
    let done = block_on(tracked(DropTag { name: "completed" }));
    println!("done={}", done);
}
