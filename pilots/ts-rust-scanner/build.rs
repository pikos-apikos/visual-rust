#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process;

use vr_lower::Lowerer;
use vr_syntax::ast::{
    AstModule, CaseArmBody, ClosureKind, Condition, ConditionTerm, Expr, IfBranch, ImplItem, Item,
    Stmt, TraitItem, VariantPayload,
};
use vr_syntax::{Lexer, Parser};

fn fail(msg: &str) -> ! {
    let _ = writeln!(std::io::stderr(), "ts-rust-scanner build.rs error: {msg}");
    process::exit(1);
}

fn check_no_opaque_expr(expr: &Expr, file: &str) -> Result<(), String> {
    match expr {
        Expr::OpaqueMacro(mac) => Err(format!(
            "{file}: opaque Rust macro `{}` is forbidden in authoritative .vr pilot modules",
            mac.path.join("::")
        )),
        Expr::Binary { left, right, .. } => {
            check_no_opaque_expr(left, file)?;
            check_no_opaque_expr(right, file)
        }
        Expr::Unary { inner, .. }
        | Expr::Paren { inner, .. }
        | Expr::Borrow { inner, .. }
        | Expr::Move { inner, .. }
        | Expr::Await { inner, .. }
        | Expr::Try { inner, .. }
        | Expr::Spawn { inner, .. } => check_no_opaque_expr(inner, file),
        Expr::Cast { expr, .. } => check_no_opaque_expr(expr, file),
        Expr::Call { callee, args, .. } => {
            check_no_opaque_expr(callee, file)?;
            for a in args {
                check_no_opaque_expr(a, file)?;
            }
            Ok(())
        }
        Expr::MethodCall { receiver, args, .. } => {
            check_no_opaque_expr(receiver, file)?;
            for a in args {
                check_no_opaque_expr(a, file)?;
            }
            Ok(())
        }
        Expr::Field { base, .. } => check_no_opaque_expr(base, file),
        Expr::Index {
            receiver, index, ..
        } => {
            check_no_opaque_expr(receiver, file)?;
            check_no_opaque_expr(index, file)
        }
        Expr::Tuple { elems, .. } | Expr::ArrayLit { elems, .. } => {
            for e in elems {
                check_no_opaque_expr(e, file)?;
            }
            Ok(())
        }
        Expr::ArrayRepeat { value, .. } => check_no_opaque_expr(value, file),
        Expr::StructLit { fields, rest, .. } => {
            for (_, val_opt, _) in fields {
                if let Some(val) = val_opt {
                    check_no_opaque_expr(val, file)?;
                }
            }
            if let Some(r) = rest {
                check_no_opaque_expr(r, file)?;
            }
            Ok(())
        }
        Expr::Range { start, end, .. } => {
            if let Some(s) = start {
                check_no_opaque_expr(s, file)?;
            }
            if let Some(e) = end {
                check_no_opaque_expr(e, file)?;
            }
            Ok(())
        }
        Expr::Channel { capacity, .. } => {
            if let Some(c) = capacity {
                check_no_opaque_expr(c, file)?;
            }
            Ok(())
        }
        Expr::Closure(cl) => match &cl.kind {
            ClosureKind::ExprFunction(e) => check_no_opaque_expr(e, file),
            ClosureKind::BlockFunction {
                body, yield_expr, ..
            } => {
                check_no_opaque_stmts(body, file)?;
                if let Some(y) = yield_expr {
                    check_no_opaque_expr(y, file)?;
                }
                Ok(())
            }
            ClosureKind::Sub(body) => check_no_opaque_stmts(body, file),
        },
        Expr::If(if_expr) => {
            check_no_opaque_condition(&if_expr.condition, file)?;
            check_no_opaque_if_branch(&if_expr.then_branch, file)?;
            for (c, b) in &if_expr.else_if_branches {
                check_no_opaque_condition(c, file)?;
                check_no_opaque_if_branch(b, file)?;
            }
            check_no_opaque_if_branch(&if_expr.else_branch, file)
        }
        Expr::Match(m) => {
            check_no_opaque_expr(&m.scrutinee, file)?;
            for arm in &m.arms {
                if let Some(g) = &arm.guard {
                    check_no_opaque_expr(g, file)?;
                }
                match &arm.body {
                    CaseArmBody::Block { stmts, yield_expr } => {
                        check_no_opaque_stmts(stmts, file)?;
                        if let Some(y) = yield_expr {
                            check_no_opaque_expr(y, file)?;
                        }
                    }
                    CaseArmBody::Expr(expr) => check_no_opaque_expr(expr, file)?,
                }
            }
            Ok(())
        }
        Expr::Block(b) => {
            check_no_opaque_stmts(&b.body, file)?;
            if let Some(y) = &b.yield_expr {
                check_no_opaque_expr(y, file)?;
            }
            Ok(())
        }
        Expr::Ident { .. } | Expr::Path { .. } | Expr::Literal { .. } => Ok(()),
    }
}

fn check_no_opaque_condition(cond: &Condition, file: &str) -> Result<(), String> {
    match cond {
        Condition::Expr(e) => check_no_opaque_expr(e, file),
        Condition::Chain { terms, .. } => {
            for t in terms {
                match t {
                    ConditionTerm::Let { expr, .. } | ConditionTerm::Expr(expr) => {
                        check_no_opaque_expr(expr, file)?;
                    }
                }
            }
            Ok(())
        }
    }
}

fn check_no_opaque_if_branch(branch: &IfBranch, file: &str) -> Result<(), String> {
    check_no_opaque_stmts(&branch.stmts, file)?;
    if let Some(y) = &branch.yield_expr {
        check_no_opaque_expr(y, file)?;
    }
    Ok(())
}

fn check_no_opaque_stmts(stmts: &[Stmt], file: &str) -> Result<(), String> {
    for stmt in stmts {
        match stmt {
            Stmt::Use(_) => {}
            Stmt::Const(c) => check_no_opaque_expr(&c.value, file)?,
            Stmt::Static(s) => check_no_opaque_expr(&s.value, file)?,
            Stmt::Dim(d) => {
                if let Some(v) = &d.value {
                    check_no_opaque_expr(v, file)?;
                }
                if let Some(eb) = &d.else_body {
                    check_no_opaque_stmts(eb, file)?;
                }
            }
            Stmt::Assign { target, value, .. } => {
                check_no_opaque_expr(target, file)?;
                check_no_opaque_expr(value, file)?;
            }
            Stmt::Using(u) => {
                check_no_opaque_expr(&u.target, file)?;
                check_no_opaque_stmts(&u.body, file)?;
            }
            Stmt::If(if_stmt) => {
                check_no_opaque_condition(&if_stmt.condition, file)?;
                check_no_opaque_stmts(&if_stmt.then_body, file)?;
                for (c, b) in &if_stmt.else_if_branches {
                    check_no_opaque_condition(c, file)?;
                    check_no_opaque_stmts(b, file)?;
                }
                if let Some(eb) = &if_stmt.else_body {
                    check_no_opaque_stmts(eb, file)?;
                }
            }
            Stmt::Match(m) => {
                check_no_opaque_expr(&m.scrutinee, file)?;
                for arm in &m.arms {
                    if let Some(g) = &arm.guard {
                        check_no_opaque_expr(g, file)?;
                    }
                    match &arm.body {
                        CaseArmBody::Block { stmts, yield_expr } => {
                            check_no_opaque_stmts(stmts, file)?;
                            if let Some(y) = yield_expr {
                                check_no_opaque_expr(y, file)?;
                            }
                        }
                        CaseArmBody::Expr(expr) => check_no_opaque_expr(expr, file)?,
                    }
                }
            }
            Stmt::Loop(l) => check_no_opaque_stmts(&l.body, file)?,
            Stmt::Block(b) => check_no_opaque_stmts(&b.body, file)?,
            Stmt::While(w) => {
                check_no_opaque_condition(&w.condition, file)?;
                check_no_opaque_stmts(&w.body, file)?;
            }
            Stmt::For(f) => {
                check_no_opaque_expr(&f.iter, file)?;
                check_no_opaque_stmts(&f.body, file)?;
            }
            Stmt::Break { value, .. } => {
                if let Some(v) = value {
                    check_no_opaque_expr(v, file)?;
                }
            }
            Stmt::Continue { .. } => {}
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    check_no_opaque_expr(v, file)?;
                }
            }
            Stmt::Expr { expr, .. } => check_no_opaque_expr(expr, file)?,
        }
    }
    Ok(())
}

fn check_no_opaque_module(module: &AstModule, file: &str) -> Result<(), String> {
    if !module.inner_attrs.is_empty() {
        return Err(format!(
            "{file}: inner OpaqueAttr is forbidden in authoritative .vr pilot modules"
        ));
    }
    for item in &module.items {
        check_no_opaque_item(item, file)?;
    }
    Ok(())
}

fn check_no_opaque_item(item: &Item, file: &str) -> Result<(), String> {
    match item {
        Item::OpaqueMacro(mac) => {
            return Err(format!(
                    "{file}: top-level opaque macro `{}` is forbidden in authoritative .vr pilot modules",
                    mac.path.join("::")
                ));
        }
        Item::Module(m) => {
            if !m.attrs.is_empty() {
                return Err(format!("{file}: OpaqueAttr forbidden on Module {}", m.name));
            }
            if let Some(sub_items) = &m.items {
                for sub in sub_items {
                    check_no_opaque_item(sub, file)?;
                }
            }
        }
        Item::TypeAlias(t) => {
            if !t.attrs.is_empty() {
                return Err(format!("{file}: OpaqueAttr forbidden on Type {}", t.name));
            }
        }
        Item::Function(f) => {
            if !f.attrs.is_empty() {
                return Err(format!(
                    "{file}: OpaqueAttr forbidden on Function {}",
                    f.name
                ));
            }
            check_no_opaque_stmts(&f.body, file)?;
        }
        Item::Sub(s) => {
            if !s.attrs.is_empty() {
                return Err(format!("{file}: OpaqueAttr forbidden on Sub {}", s.name));
            }
            check_no_opaque_stmts(&s.body, file)?;
        }
        Item::Struct(st) => {
            if !st.attrs.is_empty() {
                return Err(format!(
                    "{file}: OpaqueAttr forbidden on Struct {}",
                    st.name
                ));
            }
            for fld in &st.fields {
                if !fld.attrs.is_empty() {
                    return Err(format!(
                        "{file}: OpaqueAttr forbidden on field {}.{}",
                        st.name, fld.name
                    ));
                }
            }
        }
        Item::Enum(en) => {
            if !en.attrs.is_empty() {
                return Err(format!("{file}: OpaqueAttr forbidden on Enum {}", en.name));
            }
            for v in &en.variants {
                if !v.attrs.is_empty() {
                    return Err(format!(
                        "{file}: OpaqueAttr forbidden on variant {}::{}",
                        en.name, v.name
                    ));
                }
                if let VariantPayload::Struct(fields) = &v.payload {
                    for fld in fields {
                        if !fld.attrs.is_empty() {
                            return Err(format!(
                                "{file}: OpaqueAttr forbidden on variant field {}::{}.{}",
                                en.name, v.name, fld.name
                            ));
                        }
                    }
                }
            }
        }
        Item::Trait(tr) => {
            if !tr.attrs.is_empty() {
                return Err(format!("{file}: OpaqueAttr forbidden on Trait {}", tr.name));
            }
            for ti in &tr.items {
                match ti {
                    TraitItem::Function(f) => {
                        if !f.attrs.is_empty() {
                            return Err(format!(
                                "{file}: OpaqueAttr forbidden in Trait {}",
                                tr.name
                            ));
                        }
                        check_no_opaque_stmts(&f.body, file)?;
                    }
                    TraitItem::Sub(s) => {
                        if !s.attrs.is_empty() {
                            return Err(format!(
                                "{file}: OpaqueAttr forbidden in Trait {}",
                                tr.name
                            ));
                        }
                        check_no_opaque_stmts(&s.body, file)?;
                    }
                    TraitItem::FunctionSig(s) => {
                        if !s.attrs.is_empty() {
                            return Err(format!(
                                "{file}: OpaqueAttr forbidden in Trait {}",
                                tr.name
                            ));
                        }
                    }
                    TraitItem::SubSig(s) => {
                        if !s.attrs.is_empty() {
                            return Err(format!(
                                "{file}: OpaqueAttr forbidden in Trait {}",
                                tr.name
                            ));
                        }
                    }
                    TraitItem::AssocType { .. } => {}
                }
            }
        }
        Item::Impl(im) => {
            if !im.attrs.is_empty() {
                return Err(format!("{file}: OpaqueAttr forbidden on Impl"));
            }
            for ii in &im.items {
                match ii {
                    ImplItem::Function(f) => {
                        if !f.attrs.is_empty() {
                            return Err(format!("{file}: OpaqueAttr forbidden in Impl"));
                        }
                        check_no_opaque_stmts(&f.body, file)?;
                    }
                    ImplItem::Sub(s) => {
                        if !s.attrs.is_empty() {
                            return Err(format!("{file}: OpaqueAttr forbidden in Impl"));
                        }
                        check_no_opaque_stmts(&s.body, file)?;
                    }
                    ImplItem::AssocType { .. } => {}
                }
            }
        }
        Item::Const(c) => {
            if !c.attrs.is_empty() {
                return Err(format!("{file}: OpaqueAttr forbidden on Const {}", c.name));
            }
            check_no_opaque_expr(&c.value, file)?;
        }
        Item::Static(s) => {
            if !s.attrs.is_empty() {
                return Err(format!("{file}: OpaqueAttr forbidden on Static {}", s.name));
            }
            check_no_opaque_expr(&s.value, file)?;
        }
        Item::Use(_) => {}
    }
    Ok(())
}

fn main() {
    let manifest_dir = match env::var("CARGO_MANIFEST_DIR") {
        Ok(v) => PathBuf::from(v),
        Err(e) => fail(&format!("CARGO_MANIFEST_DIR not set: {e}")),
    };
    let out_dir = match env::var("OUT_DIR") {
        Ok(v) => PathBuf::from(v),
        Err(e) => fail(&format!("OUT_DIR not set: {e}")),
    };

    let src_dir = manifest_dir.join("src");
    let gen_dir = out_dir.join("generated");
    if let Err(e) = fs::create_dir_all(&gen_dir) {
        fail(&format!("failed to create {}: {e}", gen_dir.display()));
    }

    println!("cargo:rerun-if-changed=src");

    let entries = match fs::read_dir(&src_dir) {
        Ok(e) => e,
        Err(e) => fail(&format!("failed to read {}: {e}", src_dir.display())),
    };

    let mut vr_files: Vec<PathBuf> = Vec::new();
    for entry_res in entries {
        let entry = match entry_res {
            Ok(e) => e,
            Err(e) => fail(&format!("failed to read src entry: {e}")),
        };
        let path = entry.path();
        if path.extension().and_then(|s| s.to_str()) == Some("vr") {
            vr_files.push(path);
        }
    }
    vr_files.sort();

    if vr_files.is_empty() {
        fail("no authoritative .vr files found under src/");
    }

    let lowerer = Lowerer::new();
    for vr_path in vr_files {
        let file_name = vr_path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("<unknown>");
        let stem = vr_path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("<unknown>");
        println!("cargo:rerun-if-changed=src/{file_name}");

        let vr_source = match fs::read_to_string(&vr_path) {
            Ok(s) => s,
            Err(e) => fail(&format!("failed to read {file_name}: {e}")),
        };
        if !vr_source.is_ascii() {
            fail(&format!(
                "{file_name}: authoritative .vr source must be pure ASCII"
            ));
        }

        let lexed = Lexer::new(&vr_source).tokenize();
        if !lexed.diagnostics.is_empty() {
            let msgs: Vec<String> = lexed
                .diagnostics
                .iter()
                .map(|d| d.message.clone())
                .collect();
            fail(&format!("{file_name}: lex errors: {}", msgs.join("; ")));
        }

        let parsed = Parser::new(&vr_source, lexed.tokens).parse_module();
        if !parsed.diagnostics.is_empty() {
            let msgs: Vec<String> = parsed
                .diagnostics
                .iter()
                .map(|d| d.message.clone())
                .collect();
            fail(&format!("{file_name}: parse errors: {}", msgs.join("; ")));
        }

        if let Err(err) = check_no_opaque_module(&parsed.module, file_name) {
            fail(&err);
        }

        let lowered = match lowerer.lower_module(&vr_source, &parsed.module) {
            Ok(out) => out,
            Err(err) => {
                let msgs: Vec<String> = err.diagnostics.iter().map(|d| d.message.clone()).collect();
                fail(&format!("{file_name}: lower errors: {}", msgs.join("; ")));
            }
        };

        let out_rs = Path::new(&gen_dir).join(format!("{stem}.rs"));
        if let Err(e) = fs::write(&out_rs, lowered.rs_source) {
            fail(&format!("failed to write {}: {e}", out_rs.display()));
        }
    }
}
