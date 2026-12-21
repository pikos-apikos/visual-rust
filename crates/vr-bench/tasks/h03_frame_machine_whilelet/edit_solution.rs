#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    Push(i32),
    Pop,
    Add,
    Mul,
    Sub,
    Dup,
    Invalid(i32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineError {
    StackUnderflow,
    Overflow,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub stack: Vec<i32>,
    pub invalid_codes: Vec<i32>,
    pub executed: usize,
}

pub fn run_ops(ops: &[Op]) -> Result<Outcome, MachineError> {
    let mut pending: Vec<Op> = ops.iter().copied().rev().collect();
    let mut stack: Vec<i32> = Vec::new();
    let mut invalid_codes: Vec<i32> = Vec::new();
    let mut executed: usize = 0;

    while let Some(op) = pending.pop() {
        match op {
            Op::Push(v) => {
                stack.push(v);
                executed += 1;
            }
            Op::Pop => {
                match stack.pop() {
                    Some(_) => {
                        executed += 1;
                    }
                    None => return Err(MachineError::StackUnderflow),
                }
            }
            Op::Add => {
                let rhs = match stack.pop() {
                    Some(v) => v,
                    None => return Err(MachineError::StackUnderflow),
                };
                let lhs = match stack.pop() {
                    Some(v) => v,
                    None => return Err(MachineError::StackUnderflow),
                };
                match lhs.checked_add(rhs) {
                    Some(sum) => {
                        stack.push(sum);
                        executed += 1;
                    }
                    None => return Err(MachineError::Overflow),
                }
            }
            Op::Mul => {
                let rhs = match stack.pop() {
                    Some(v) => v,
                    None => return Err(MachineError::StackUnderflow),
                };
                let lhs = match stack.pop() {
                    Some(v) => v,
                    None => return Err(MachineError::StackUnderflow),
                };
                match lhs.checked_mul(rhs) {
                    Some(prod) => {
                        stack.push(prod);
                        executed += 1;
                    }
                    None => return Err(MachineError::Overflow),
                }
            }
            Op::Sub => {
                let rhs = match stack.pop() {
                    Some(v) => v,
                    None => return Err(MachineError::StackUnderflow),
                };
                let lhs = match stack.pop() {
                    Some(v) => v,
                    None => return Err(MachineError::StackUnderflow),
                };
                match lhs.checked_sub(rhs) {
                    Some(diff) => {
                        stack.push(diff);
                        executed += 1;
                    }
                    None => return Err(MachineError::Overflow),
                }
            }
            Op::Dup => {
                match stack.last().copied() {
                    Some(top) => {
                        stack.push(top);
                        executed += 1;
                    }
                    None => return Err(MachineError::StackUnderflow),
                }
            }
            Op::Invalid(code) => {
                invalid_codes.push(code);
            }
        }
    }

    return Ok(Outcome {
        stack,
        invalid_codes,
        executed,
    });
}
