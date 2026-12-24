fn scan_sum(block: i32) -> i32 {
    let mut total: i32 = 0;
    let mut i: i32 = 0;
    'outer: loop {
        if i >= block {
            break 'outer;
        }
        i += 1;
        if i == 2 {
            continue 'outer;
        }
        total += i;
    }

    'rows: for r in 0..4 {
        let mut c: i32 = 0;
        'cols: while c < 4 {
            c += 1;
            if r == 1 && c == 2 {
                continue 'rows;
            }
            if r == 2 && c == 3 {
                break 'cols;
            }
            if r == 3 && c == 2 {
                break 'rows;
            }
            total += 1;
        }
    }

    'done: {
        if total > 0 {
            total += 10;
            break 'done;
        }
        total = -1;
    }

    return total;
}

fn main() {
    println!("{}", scan_sum(5));
}
