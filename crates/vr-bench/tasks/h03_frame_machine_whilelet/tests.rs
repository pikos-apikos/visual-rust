extern crate solution;

use solution::{run_ops, MachineError, Op, Outcome};

fn main() {
    let ops = [
        Op::Push(3),
        Op::Push(4),
        Op::Add,
        Op::Invalid(99),
        Op::Push(5),
        Op::Mul,
        Op::Push(1),
        Op::Pop,
    ];
    assert_eq!(
        run_ops(&ops),
        Ok(Outcome {
            stack: vec![35],
            invalid_codes: vec![99],
            executed: 7,
        })
    );

    assert_eq!(run_ops(&[Op::Pop]), Err(MachineError::StackUnderflow));
    assert_eq!(run_ops(&[Op::Push(1), Op::Add]), Err(MachineError::StackUnderflow));
    assert_eq!(
        run_ops(&[Op::Push(i32::MAX), Op::Push(1), Op::Add]),
        Err(MachineError::Overflow)
    );
    assert_eq!(
        run_ops(&[Op::Push(i32::MAX), Op::Push(2), Op::Mul]),
        Err(MachineError::Overflow)
    );
}
