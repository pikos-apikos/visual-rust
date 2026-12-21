extern crate solution;

use solution::{eval, eval_all, EvalError, Expr};

fn main() {
    let vars = vec![(String::from("x"), 10), (String::from("y"), 3)];
    let e = Expr::Div(
        Box::new(Expr::Add(
            Box::new(Expr::Mul(
                Box::new(Expr::Var(String::from("x"))),
                Box::new(Expr::Lit(2)),
            )),
            Box::new(Expr::Var(String::from("y"))),
        )),
        Box::new(Expr::Sub(Box::new(Expr::Lit(6)), Box::new(Expr::Lit(1)))),
    );
    assert_eq!(eval(&e, &vars), Ok(4));

    assert_eq!(
        eval(&Expr::Var(String::from("z")), &vars),
        Err(EvalError::MissingVariable(String::from("z")))
    );
    assert_eq!(
        eval(&Expr::Div(Box::new(Expr::Lit(5)), Box::new(Expr::Lit(0))), &vars),
        Err(EvalError::DivisionByZero)
    );
    assert_eq!(
        eval(&Expr::Div(Box::new(Expr::Lit(i64::MIN)), Box::new(Expr::Lit(-1))), &vars),
        Err(EvalError::Overflow)
    );
    assert_eq!(
        eval_all(&[Expr::Lit(1), Expr::Var(String::from("x"))], &vars),
        Ok(vec![1, 10])
    );
}
