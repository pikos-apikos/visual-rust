extern crate solution;

use solution::{run_ops, MachineError, Op, Outcome};

fn main() {
    let ops = [
        Op::Push(10),
        Op::Dup,
        Op::Push(3),
        Op::Sub,
        Op::Add,
    ];
    assert_eq!(
        run_ops(&ops),
        Ok(Outcome {
            stack: vec![17],
            invalid_codes: vec![],
            executed: 5,
        })
    );

    assert_eq!(run_ops(&[Op::Dup]), Err(MachineError::StackUnderflow));
    assert_eq!(run_ops(&[Op::Push(1), Op::Sub]), Err(MachineError::StackUnderflow));
    assert_eq!(
        run_ops(&[Op::Push(i32::MIN), Op::Push(1), Op::Sub]),
        Err(MachineError::Overflow)
    );
}
