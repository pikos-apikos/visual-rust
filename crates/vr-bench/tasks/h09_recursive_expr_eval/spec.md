Implement a checked recursive arithmetic expression evaluator:

1. Define `(derive Debug/Clone/PartialEq/Eq) pub enum Expr`:
   - `Lit(i64)`
   - `Var(String)`
   - `Add(Box<Expr>, Box<Expr>)`
   - `Sub(Box<Expr>, Box<Expr>)`
   - `Mul(Box<Expr>, Box<Expr>)`
   - `Div(Box<Expr>, Box<Expr>)`
2. Define `(derive Debug/Clone/PartialEq/Eq) pub enum EvalError`:
   - `DivisionByZero`
   - `MissingVariable(String)`
   - `Overflow`
3. Implement `pub fn eval(expr: &Expr, vars: &[(String, i64)]) -> Result<i64, EvalError>`:
   - `Lit(v)`: return `Ok(*v)`.
   - `Var(name)`: find the first matching `(k, v)` in `vars` where `k == name`; if absent, return `Err(EvalError::MissingVariable(name.clone()))`.
   - `Add`/`Sub`/`Mul`: evaluate left then right recursively; use `checked_add`/`checked_sub`/`checked_mul`, returning `Err(EvalError::Overflow)` on overflow.
   - `Div`: evaluate left then right; if `rhs == 0`, return `Err(EvalError::DivisionByZero)`; otherwise use `lhs.checked_div(rhs)` returning `Err(EvalError::Overflow)` on overflow (e.g., `i64::MIN / -1`).
4. Implement `pub fn eval_all(exprs: &[Expr], vars: &[(String, i64)]) -> Result<Vec<i64>, EvalError>`:
   - Evaluate every expression in `exprs` in order, short-circuiting on the first error.
