extern crate solution;

use solution::{eval, EvalError, Expr};

fn main() {
    let vars = vec![(String::from("x"), 17)];
    let e = Expr::Neg(Box::new(Expr::Rem(
        Box::new(Expr::Var(String::from("x"))),
        Box::new(Expr::Lit(5)),
    )));
    assert_eq!(eval(&e, &vars), Ok(-2));

    assert_eq!(
        eval(&Expr::Neg(Box::new(Expr::Lit(i64::MIN))), &vars),
        Err(EvalError::Overflow)
    );
    assert_eq!(
        eval(&Expr::Rem(Box::new(Expr::Lit(5)), Box::new(Expr::Lit(0))), &vars),
        Err(EvalError::DivisionByZero)
    );
    assert_eq!(
        eval(&Expr::Rem(Box::new(Expr::Lit(i64::MIN)), Box::new(Expr::Lit(-1))), &vars),
        Err(EvalError::Overflow)
    );
}
