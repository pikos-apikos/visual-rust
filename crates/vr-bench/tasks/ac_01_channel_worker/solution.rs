pub fn sum_in_worker(items: Vec<i64>) -> i64 {
    let (tx, rx) = std::sync::mpsc::channel();
    let handle = std::thread::spawn(move || -> i64 {
        let mut total: i64 = 0;
        while let Ok(val) = rx.recv() {
            total += val;
        }
        return total;
    });
    for item in items {
        let _ = tx.send(item);
    }
    drop(tx);
    match handle.join() {
        Ok(sum) => {
            return sum;
        }
        Err(_) => {
            return 0;
        }
    }
}
