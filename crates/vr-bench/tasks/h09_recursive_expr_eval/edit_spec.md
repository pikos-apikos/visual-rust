Add unary negation and checked remainder to `Expr` while preserving all existing behavior:

- Add `Expr::Neg(Box<Expr>)`: evaluate inner expression and return `val.checked_neg()`, or `Err(EvalError::Overflow)` on overflow (e.g. `i64::MIN`).
- Add `Expr::Rem(Box<Expr>, Box<Expr>)`: evaluate left then right; if `rhs == 0`, return `Err(EvalError::DivisionByZero)`; otherwise return `lhs.checked_rem(rhs)`, or `Err(EvalError::Overflow)` on overflow (e.g. `i64::MIN % -1`).
