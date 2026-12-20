use std::future::Future;
use std::rc::Rc;

fn require_send<F>(fut: F) -> F
where
    F: Future + Send,
{
    return fut;
}

async fn noop() -> i32 {
    return 1;
}

async fn not_send() -> i32 {
    let rc = Rc::new(7);
    let v = noop().await;
    return *rc + v;
}

pub fn check_send() {
    let _ = require_send(not_send());
}
