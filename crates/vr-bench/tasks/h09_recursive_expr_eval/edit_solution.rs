#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expr {
    Lit(i64),
    Var(String),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
    Rem(Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvalError {
    DivisionByZero,
    MissingVariable(String),
    Overflow,
}

pub fn eval(expr: &Expr, vars: &[(String, i64)]) -> Result<i64, EvalError> {
    match expr {
        Expr::Lit(v) => return Ok(*v),
        Expr::Var(name) => {
            for (k, v) in vars.iter() {
                if k == name {
                    return Ok(*v);
                }
            }
            return Err(EvalError::MissingVariable(name.clone()));
        }
        Expr::Add(l, r) => {
            let lv = eval(l, vars)?;
            let rv = eval(r, vars)?;
            match lv.checked_add(rv) {
                Some(v) => return Ok(v),
                None => return Err(EvalError::Overflow),
            }
        }
        Expr::Sub(l, r) => {
            let lv = eval(l, vars)?;
            let rv = eval(r, vars)?;
            match lv.checked_sub(rv) {
                Some(v) => return Ok(v),
                None => return Err(EvalError::Overflow),
            }
        }
        Expr::Mul(l, r) => {
            let lv = eval(l, vars)?;
            let rv = eval(r, vars)?;
            match lv.checked_mul(rv) {
                Some(v) => return Ok(v),
                None => return Err(EvalError::Overflow),
            }
        }
        Expr::Div(l, r) => {
            let lv = eval(l, vars)?;
            let rv = eval(r, vars)?;
            if rv == 0 {
                return Err(EvalError::DivisionByZero);
            }
            match lv.checked_div(rv) {
                Some(v) => return Ok(v),
                None => return Err(EvalError::Overflow),
            }
        }
        Expr::Neg(inner) => {
            let v = eval(inner, vars)?;
            match v.checked_neg() {
                Some(neg) => return Ok(neg),
                None => return Err(EvalError::Overflow),
            }
        }
        Expr::Rem(l, r) => {
            let lv = eval(l, vars)?;
            let rv = eval(r, vars)?;
            if rv == 0 {
                return Err(EvalError::DivisionByZero);
            }
            match lv.checked_rem(rv) {
                Some(rem) => return Ok(rem),
                None => return Err(EvalError::Overflow),
            }
        }
    }
}

pub fn eval_all(exprs: &[Expr], vars: &[(String, i64)]) -> Result<Vec<i64>, EvalError> {
    let mut out: Vec<i64> = Vec::with_capacity(exprs.len());
    for e in exprs.iter() {
        out.push(eval(e, vars)?);
    }
    return Ok(out);
}
