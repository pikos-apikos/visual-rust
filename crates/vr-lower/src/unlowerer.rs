use vr_spans::Diagnostic;
use vr_syntax::AstModule;

use crate::formatter::Formatter;
use crate::rs_parser::parse_rust_to_vr_ast;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnlowerError {
    pub diagnostics: Vec<Diagnostic>,
}

/// Deterministic `.rs -> .vr` unlowerer for the supported Rust image.
///
/// Unsupported Rust constructs return structured `VR3001` (`UnsupportedRust`)
/// diagnostics carrying exact `.rs` byte spans.
#[derive(Debug, Default)]
pub struct Unlowerer;

impl Unlowerer {
    #[must_use]
    pub const fn new() -> Self {
        Self
    }

    /// Parses supported Rust source into a Visual Rust `AstModule`.
    ///
    /// # Errors
    /// Returns `UnlowerError` with structured `VR3001` diagnostics for any
    /// unsupported Rust construct or syntax error.
    pub fn unlower_to_ast(&self, rs_source: &str) -> Result<AstModule, UnlowerError> {
        parse_rust_to_vr_ast(rs_source).map_err(|diagnostics| UnlowerError { diagnostics })
    }

    /// Unlowers supported Rust source into canonical Visual Rust (`.vr`) text.
    ///
    /// # Errors
    /// Returns `UnlowerError` with structured `VR3001` diagnostics for any
    /// unsupported Rust construct.
    pub fn unlower(&self, rs_source: &str) -> Result<String, UnlowerError> {
        let ast = self.unlower_to_ast(rs_source)?;
        Ok(Formatter::new().format_module(&ast))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lowerer;

    #[test]
    fn rejects_unsupported_rust_with_exact_spans() {
        let rs = "fn bad() {\n    unsafe { }\n}\n";
        let res = Unlowerer::new().unlower(rs);
        assert!(res.is_err());
        if let Err(UnlowerError { diagnostics }) = res {
            assert_eq!(diagnostics[0].code.as_deref(), Some("VR3001"));
            assert!(diagnostics[0].message.contains("unsafe"));
            let span = diagnostics[0].spans[0].span;
            assert_eq!(rs.get(span.start..span.end), Some("unsafe"));
        }

        let rs_loop_expr = "fn bad2() {\n    let x = loop { break 1; };\n}\n";
        let res2 = Unlowerer::new().unlower(rs_loop_expr);
        assert!(matches!(
            res2,
            Err(UnlowerError { ref diagnostics })
                if diagnostics[0].code.as_deref() == Some("VR3001")
                    && diagnostics[0].message.contains("loop")
        ));
    }

    #[test]
    fn rejects_newline_separated_unsafe_and_ref_patterns() {
        let rs = "fn f() { unsafe\n{} }\n";
        let res = Unlowerer::new().unlower(rs);
        assert!(res.is_err());
        if let Err(UnlowerError { diagnostics }) = res {
            assert_eq!(diagnostics[0].code.as_deref(), Some("VR3001"));
            let span = diagnostics[0].spans[0].span;
            assert_eq!(rs.get(span.start..span.end), Some("unsafe"));
        }

        let rs_ref = "fn g(x: Option<i32>) { match x { Some(ref v) => {} None => {} } }\n";
        let res_ref = Unlowerer::new().unlower(rs_ref);
        assert!(matches!(
            res_ref,
            Err(UnlowerError { ref diagnostics })
                if diagnostics[0].code.as_deref() == Some("VR3001")
                    && diagnostics[0].message.contains("ref")
        ));
    }

    #[test]
    fn unlowers_comments_strings_escaped_char_quotes_and_unicode_idents() -> Result<(), UnlowerError>
    {
        let rs = "\
// unsafe extern mod loop if let ref
/* nested /* unsafe */ comment */
fn ok() {
    let \u{03b1}unsafe = 1;
    let q = '\\'';
    println!(\"unsafe extern if let loop ref\");
    let raw = r#\"unsafe { }\"#;
}
";
        let vr = Unlowerer::new().unlower(rs)?;
        assert!(vr.contains("Sub ok()"));
        assert!(vr.contains("Dim \u{03b1}unsafe = 1"));
        assert!(vr.contains("Dim q = '\\''"));
        assert!(vr.contains("End Sub"));
        Ok(())
    }

    #[test]
    fn allows_empty_and_comment_only_module() {
        assert_eq!(
            Unlowerer::new().unlower("   \n// unsafe comment\n"),
            Ok(String::new())
        );
    }

    #[test]
    fn unlowers_using_borrow_blocks_concurrency_shims_and_strips_synthetic_async_trait_attr()
    -> Result<(), UnlowerError> {
        let rs = "\
#[allow(async_fn_in_trait)]
pub trait Worker {
    async fn run(&self) -> i32;
}

pub fn demo() {
    let mut buf: Vec<i32> = Vec::new();
    {
        let out = &mut buf;
        out.push(1);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::spawn(move || {
        let _ = rx.recv();
    });
    let _ = tx.send(1);
}
";
        let vr = Unlowerer::new().unlower(rs)?;
        assert!(!vr.contains("allow(async_fn_in_trait)"));
        assert!(vr.contains("Public Trait Worker"));
        assert!(vr.contains("Using Borrow Mutable out = buf"));
        assert!(vr.contains("End Using"));
        assert!(vr.contains("Dim (tx, rx) = Channel()"));
        assert!(vr.contains("Spawn Move Sub()"));

        // Verify R3: re-parsing and re-lowering the unlowered .vr succeeds cleanly.
        let parsed = vr_syntax::parse(&vr);
        assert!(
            parsed.diagnostics.is_empty(),
            "re-parse failed: {:?}",
            parsed.diagnostics
        );
        assert!(Lowerer::new().lower_module(&vr, &parsed.module).is_ok());
        Ok(())
    }

    #[test]
    fn unlowers_unlabeled_block_and_rejects_nested_or_untyped_tail_expressions() {
        let bare = "fn f() {\n    {\n        let x = 1;\n    }\n}\n";
        let vr = Unlowerer::new().unlower(bare);
        assert!(vr.is_ok(), "unlabeled block should unlower: {vr:?}");
        if let Ok(vr) = vr {
            assert!(
                vr.contains("Block\n        Dim x = 1\n    End Block"),
                "{vr}"
            );
            let parsed = vr_syntax::parse(&vr);
            assert!(parsed.diagnostics.is_empty());
            let lowered = Lowerer::new().lower_module(&vr, &parsed.module);
            assert!(lowered.is_ok());
        }

        // Value-position loop, nested block tail, and tail if without else remain fail-closed.
        for bad in [
            "fn f() -> i32 { let x = loop { break 1; }; return x; }\n",
            "fn f(c: bool) { if c { 42 } }\n",
            "fn f(c: bool) -> i32 { if c { 1 } }\n",
        ] {
            assert!(
                matches!(
                    Unlowerer::new().unlower(bad),
                    Err(UnlowerError { ref diagnostics })
                        if diagnostics[0].code.as_deref() == Some("VR3001")
                ),
                "expected VR3001 for: {bad}"
            );
        }
    }

    #[test]
    fn preserves_user_parens_and_unwraps_only_synthetic_struct_lit_header_parens_r3a() {
        let vr = "\
Public Struct Point
    Public x: i32
End Struct

Public Function check_headers(a: i32, b: i32, x: i32) Returns i32
    If (a + b) > 0 Then
        Return 1
    End If
    While (x > 0)
        Return 2
    End While
    Match (x)
        Case _
            Dim _ = 0
    End Match
    If Point { x: 1 }.x > 0 Then
        Return 3
    End If
    Return 0
End Function
";
        let parsed1 = vr_syntax::parse(vr);
        assert!(parsed1.diagnostics.is_empty());
        let lowered1 = Lowerer::new().lower_module(vr, &parsed1.module);
        assert!(lowered1.is_ok());
        if let Ok(out1) = lowered1 {
            let unlowered = Unlowerer::new().unlower(&out1.rs_source);
            assert!(unlowered.is_ok(), "unlower failed: {unlowered:?}");
            if let Ok(vr2) = unlowered {
                assert!(
                    vr2.contains("If (a + b) > 0 Then"),
                    "lost user parens: {vr2}"
                );
                assert!(vr2.contains("While (x > 0)"), "lost while parens: {vr2}");
                assert!(vr2.contains("Match (x)"), "lost match parens: {vr2}");
                let parsed2 = vr_syntax::parse(&vr2);
                assert!(parsed2.diagnostics.is_empty());
                if let Ok(out2) = Lowerer::new().lower_module(&vr2, &parsed2.module) {
                    assert_eq!(out2.rs_source, out1.rs_source);
                }
            }
        }
    }

    #[test]
    fn round_trips_escaped_vr_keywords_and_rust_raw_idents_losslessly() {
        let rs = concat!(
            "pub fn span_len(start: usize, end: usize, r#match: usize) -> usize {\n",
            "    let dim = end - start;\n",
            "    return dim + r#match;\n",
            "}\n",
        );
        let vr = Unlowerer::new().unlower(rs);
        assert!(vr.is_ok(), "unlower failed: {vr:?}");
        if let Ok(vr) = vr {
            assert!(vr.contains("`end`: usize"), "expected escaped end: {vr}");
            assert!(
                vr.contains("`match`: usize"),
                "expected escaped match: {vr}"
            );
            assert!(vr.contains("Dim `dim` ="), "expected escaped dim: {vr}");
            let parsed = vr_syntax::parse(&vr);
            assert!(
                parsed.diagnostics.is_empty(),
                "parse failed: {:?}",
                parsed.diagnostics
            );
            let lowered = Lowerer::new().lower_module(&vr, &parsed.module);
            assert!(lowered.is_ok(), "lower failed: {lowered:?}");
            if let Ok(out) = lowered {
                // `end` and `dim` lower back to plain Rust idents; `match` lowers to `r#match`.
                assert!(out.rs_source.contains("end: usize"), "{}", out.rs_source);
                assert!(out.rs_source.contains("let dim = end - start;"));
                assert!(out.rs_source.contains("r#match: usize"));
                assert!(out.rs_source.contains("return dim + r#match;"));
            }
        }

        // Raw-forbidden identifiers still fail closed with VR3001.
        for bad in [
            "pub fn bad() { let r#self = 1; }\n",
            "pub fn bad() { let r#crate = 1; }\n",
            "pub fn bad() { let r#super = 1; }\n",
        ] {
            assert!(
                Unlowerer::new().unlower(bad).is_err(),
                "expected err: {bad}"
            );
        }
    }

    #[test]
    fn handles_adversarial_deep_nesting_and_malformed_rust_without_panicking() {
        let deep_parens = format!(
            "fn f() {{ let x = {}1{}; }}",
            "(".repeat(200),
            ")".repeat(200)
        );
        assert!(Unlowerer::new().unlower(&deep_parens).is_err());

        let deep_refs = format!("fn f() {{ let x = {}1; }}", "&".repeat(200));
        assert!(Unlowerer::new().unlower(&deep_refs).is_err());

        let deep_types = format!("fn f(x: {}i32{}) {{}}", "Vec<".repeat(200), ">".repeat(200));
        assert!(Unlowerer::new().unlower(&deep_types).is_err());

        let malformed_gt = "fn f(x: Vec<i32>>) {}\nfn ok() -> i32 { return 1; }\n";
        assert!(Unlowerer::new().unlower(malformed_gt).is_err());

        let garbage = "))) {{{ ::: === fn ::: <<< >>> ;;;";
        assert!(Unlowerer::new().unlower(garbage).is_err());
    }

    #[test]
    fn rejects_inline_assembly_macros_at_full_invocation_span() {
        let rs = "fn f() {\n    std::arch::asm!(\"nop\");\n}\n";
        let res = Unlowerer::new().unlower(rs);
        assert!(res.is_err());
        if let Err(UnlowerError { diagnostics }) = res {
            assert_eq!(diagnostics[0].code.as_deref(), Some("VR3001"));
            assert!(diagnostics[0].message.contains("inline assembly"));
            let sp = diagnostics[0].spans[0].span;
            assert_eq!(rs.get(sp.start..sp.end), Some("std::arch::asm!(\"nop\")"));
        }

        let top = "core::arch::global_asm!(\".nop\");\n";
        assert!(matches!(
            Unlowerer::new().unlower_to_ast(top),
            Err(UnlowerError { ref diagnostics })
                if diagnostics[0].code.as_deref() == Some("VR3001")
        ));
    }

    #[test]
    fn allows_anonymous_lifetime_in_borrow_and_type_args_and_rejects_in_decl_and_where() {
        let valid = "pub fn anon(x: &'_ i32, s: Scanner<'_>) -> &'_ i32 { x }\n";
        let vr = Unlowerer::new().unlower(valid);
        assert!(vr.is_ok(), "unlower failed: {vr:?}");
        if let Ok(vr) = vr {
            assert!(vr.contains("Borrow Lifetime _ i32"), "{vr}");
            assert!(vr.contains("Scanner Of Lifetime _"), "{vr}");
            assert!(vr.contains("Return x"), "{vr}");
        }

        for bad in [
            "pub fn bad<'_>(x: &'_ i32) -> &'_ i32 { return x; }\n",
            "pub fn bad<T>(x: T) -> T where T: '_ { return x; }\n",
            "pub fn bad<'a>(x: &'a i32) -> &'a i32 where '_: 'a { return x; }\n",
        ] {
            let res = Unlowerer::new().unlower(bad);
            assert!(res.is_err(), "expected VR3001 for: {bad}");
            if let Err(UnlowerError { diagnostics }) = res {
                assert_eq!(diagnostics[0].code.as_deref(), Some("VR3001"));
                let sp = diagnostics[0].spans[0].span;
                assert_eq!(bad.get(sp.start..sp.end), Some("'_"));
            }
        }
    }

    #[test]
    fn round_trips_wave2_const_static_arrays_tails_and_expr_match_arms() {
        let rs = concat!(
            "pub const LIMIT: usize = 5;\n",
            "static TABLE: [u8; LIMIT] = [1, 2, 3, 4, 5];\n",
            "static ZEROS: [u8; 4] = [0; 4];\n",
            "pub fn check(x: i32) -> i32 {\n",
            "    match x {\n",
            "        0 => return 10,\n",
            "        1 => { println!(\"one\") }\n",
            "        _ => println!(\"other\"),\n",
            "    };\n",
            "    let f = |n: i32| -> i32 { n + 1 };\n",
            "    f(x)\n",
            "}\n",
            "pub fn unit_tail(x: i32) {\n",
            "    println!(\"{}\", x)\n",
            "}\n",
        );
        let vr1 = Unlowerer::new().unlower(rs);
        assert!(vr1.is_ok(), "unlower failed: {vr1:?}");
        if let Ok(vr1) = vr1 {
            // >4 elements formats multiline with trailing comma; <=4 stays single-line
            assert!(vr1.contains("Static TABLE: [u8; LIMIT] = [\n"), "{vr1}");
            assert!(vr1.contains("Static ZEROS: [u8; 4] = [0; 4]\n"), "{vr1}");
            assert!(vr1.contains("Case 0\n            Return 10\n"), "{vr1}");
            assert!(vr1.contains("Case 1 => println!(\"one\")\n"), "{vr1}");

            let parsed1 = vr_syntax::parse(&vr1);
            assert!(
                parsed1.diagnostics.is_empty(),
                "parse failed: {:?}\nVR:\n{vr1}",
                parsed1.diagnostics
            );
            let vr_fmt = crate::Formatter::new().format_module(&parsed1.module);
            assert_eq!(vr1, vr_fmt, "R2 idempotence failed");

            let lowered1 = Lowerer::new().lower_module(&vr1, &parsed1.module);
            assert!(lowered1.is_ok(), "lower failed: {lowered1:?}");
            if let Ok(out1) = lowered1 {
                let vr2 = Unlowerer::new().unlower(&out1.rs_source);
                assert!(vr2.is_ok(), "second unlower failed: {vr2:?}");
                if let Ok(vr2) = vr2 {
                    let parsed2 = vr_syntax::parse(&vr2);
                    assert!(parsed2.diagnostics.is_empty());
                    if let Ok(out2) = Lowerer::new().lower_module(&vr2, &parsed2.module) {
                        assert_eq!(out2.rs_source, out1.rs_source, "R3 stability failed");
                    }
                }
            }
        }

        // Fail-closed Wave 2 checks: static mut, const async fn, invalid return/closure forms
        for bad in [
            "static mut BAD: i32 = 1;\n",
            "const async fn bad() -> i32 { return 1; }\n",
            "fn bad_bare_ret() -> i32 { return; }\n",
            "fn bad_mixed_closure(c: bool) { let g = |x: i32| { if c { return; } return x; }; }\n",
            "fn bad_sub_ret() { return 1; }\n",
        ] {
            assert!(
                Unlowerer::new().unlower(bad).is_err(),
                "expected VR3001 for: {bad}"
            );
        }

        // Round-trip: range ending in array literal, Self::N array length, unit-fn & unit-closure bare `return;`.
        let edge_rs = concat!(
            "impl S {\n",
            "    fn arr(x: [u8; Self::N]) {\n",
            "        let r1 = [0]..[1];\n",
            "        let r2 = ..[1, 2];\n",
            "        let f = || -> () {\n",
            "            return;\n",
            "        };\n",
            "        let _ = (x, r1, r2, f);\n",
            "    }\n",
            "    fn unit_fn() -> () {\n",
            "        return;\n",
            "    }\n",
            "}\n",
        );
        let vr_edge = Unlowerer::new().unlower(edge_rs);
        assert!(vr_edge.is_ok(), "unlower failed: {vr_edge:?}");
        if let Ok(vr_edge) = vr_edge {
            assert!(vr_edge.contains("[u8; Self::N]"), "{vr_edge}");
            assert!(vr_edge.contains("[0]..[1]"), "{vr_edge}");
            assert!(vr_edge.contains("..[1, 2]"), "{vr_edge}");
            assert!(vr_edge.contains("Return ()"), "{vr_edge}");
            let parsed = vr_syntax::parse(&vr_edge);
            assert!(
                parsed.diagnostics.is_empty(),
                "re-parse failed: {:?}\nVR:\n{vr_edge}",
                parsed.diagnostics
            );
            let lowered = Lowerer::new().lower_module(&vr_edge, &parsed.module);
            assert!(lowered.is_ok(), "lower failed: {lowered:?}");
        }
    }

    #[test]
    fn round_trips_wave1_constructs_and_rejects_fail_closed_edge_cases() {
        let rs = concat!(
            "use crate::frontend::Scanner;\n",
            "use std::collections::{BTreeMap, BTreeSet};\n",
            "use super::prelude::*;\n",
            "pub(super) fn helper(b: u8) -> usize {\n",
            "    let ch = b'x';\n",
            "    let bytes = b\"hi\";\n",
            "    if b as i32 < 300 {\n",
            "        return ch as u32 as usize + bytes.len();\n",
            "    }\n",
            "    return (b as usize) + 1;\n",
            "}\n",
            "pub(in crate::scope) fn scoped() -> i32 {\n",
            "    return 1;\n",
            "}\n",
        );
        let vr1 = Unlowerer::new().unlower(rs);
        assert!(vr1.is_ok(), "unlower failed: {vr1:?}");
        if let Ok(vr1) = vr1 {
            let parsed1 = vr_syntax::parse(&vr1);
            assert!(
                parsed1.diagnostics.is_empty(),
                "parse failed: {:?}\nVR:\n{vr1}",
                parsed1.diagnostics
            );
            let vr_fmt = crate::Formatter::new().format_module(&parsed1.module);
            assert_eq!(vr1, vr_fmt, "R2 idempotence failed");
            let lowered1 = Lowerer::new().lower_module(&vr1, &parsed1.module);
            assert!(lowered1.is_ok(), "lower failed: {lowered1:?}");
            if let Ok(out1) = lowered1 {
                let vr2 = Unlowerer::new().unlower(&out1.rs_source);
                assert!(vr2.is_ok(), "second unlower failed: {vr2:?}");
                if let Ok(vr2) = vr2 {
                    let parsed2 = vr_syntax::parse(&vr2);
                    assert!(parsed2.diagnostics.is_empty());
                    if let Ok(out2) = Lowerer::new().lower_module(&vr2, &parsed2.module) {
                        assert_eq!(out2.rs_source, out1.rs_source, "R3 stability failed");
                    }
                }
            }
        }

        // Fail-closed Wave 1 edge cases MUST reject with VR3001.
        for bad in [
            "use std::collections::{};\n",
            "use *;\n",
            "use std::fmt as _;\n",
            "pub fn raw_byte() { let b = br\"abc\"; }\n",
            "pub fn raw_ptr(x: usize) -> usize { return x as *const u8 as usize; }\n",
            "pub(self) fn f() {}\n",
            "pub(in self::sub) fn f() {}\n",
            "use {crate::a, super::b};\n",
            "use foo::{crate::a};\n",
            "use { * };\n",
            "fn f() { let b = b'x; }\n",
            "fn f() { let b = b'\n'; }\n",
            "fn f() { let b = b'\u{00e9}'; }\n",
            "fn f() { let b = b\"unterminated; }\n",
            "fn f() { let b = b\"\u{00e9}\"; }\n",
        ] {
            assert!(
                Unlowerer::new().unlower(bad).is_err(),
                "expected VR3001 for: {bad}"
            );
        }
    }

    #[test]
    fn round_trips_escaped_generics_where_assoc_types_grouped_glob_and_borrow_cast_cmp() {
        let rs = concat!(
            "use foo::{a, *};\n",
            "pub fn identity<r#match>(x: r#match) -> r#match where r#match: Copy {\n",
            "    return x;\n",
            "}\n",
            "pub trait Marker {\n",
            "    type r#match;\n",
            "}\n",
            "impl Marker for i32 {\n",
            "    type r#match = i32;\n",
            "}\n",
            "pub fn cmp_ref(x: &i32, y: &i32) -> bool {\n",
            "    return x as &i32 < y;\n",
            "}\n",
            "pub fn cmp_mut(x: &mut i32, y: &mut i32) -> bool {\n",
            "    return x as &mut i32 > y;\n",
            "}\n",
        );
        let vr1 = Unlowerer::new().unlower(rs);
        assert!(vr1.is_ok(), "unlower failed: {vr1:?}");
        if let Ok(vr1) = vr1 {
            assert!(vr1.contains("Use foo::{a, *}"), "missing glob: {vr1}");
            assert!(
                vr1.contains("Function identity Of `match`(x: `match`) Returns `match` Where `match` Implements Copy"),
                "missing escaped generic: {vr1}"
            );
            assert!(vr1.contains("Type `match`\n"), "missing trait assoc: {vr1}");
            assert!(
                vr1.contains("Type `match` = i32\n"),
                "missing impl assoc: {vr1}"
            );

            let parsed1 = vr_syntax::parse(&vr1);
            assert!(
                parsed1.diagnostics.is_empty(),
                "parse failed: {:?}\nVR:\n{vr1}",
                parsed1.diagnostics
            );
            let vr_fmt = crate::Formatter::new().format_module(&parsed1.module);
            assert_eq!(vr1, vr_fmt, "R2 idempotence failed");

            let lowered1 = Lowerer::new().lower_module(&vr1, &parsed1.module);
            assert!(lowered1.is_ok(), "lower failed: {lowered1:?}");
            if let Ok(out1) = lowered1 {
                assert!(out1.rs_source.contains("use foo::{a, *};"));
                assert!(out1.rs_source.contains(
                    "pub fn identity<r#match>(x: r#match) -> r#match where r#match: Copy"
                ));
                assert!(out1.rs_source.contains("type r#match;"));
                assert!(out1.rs_source.contains("type r#match = i32;"));

                let vr2 = Unlowerer::new().unlower(&out1.rs_source);
                assert!(vr2.is_ok(), "second unlower failed: {vr2:?}");
                if let Ok(vr2) = vr2 {
                    let parsed2 = vr_syntax::parse(&vr2);
                    assert!(parsed2.diagnostics.is_empty());
                    if let Ok(out2) = Lowerer::new().lower_module(&vr2, &parsed2.module) {
                        assert_eq!(out2.rs_source, out1.rs_source, "R3 stability failed");
                    }
                }
            }
        }
    }

    #[test]
    fn round_trips_wave3_module_closure_patterns_tail_match_if_and_impl_trait() {
        let rs = concat!(
            "pub mod helper;\n",
            "pub(crate) mod module;\n",
            "pub fn classify(x: i32) -> i32 {\n",
            "    match x {\n",
            "        0 => 10,\n",
            "        1 => { let y = 20; y }\n",
            "        2 => return 30,\n",
            "        _ => 40,\n",
            "    }\n",
            "}\n",
            "pub fn branch_val(x: i32) -> i32 {\n",
            "    if x < 0 {\n",
            "        -1\n",
            "    } else if x == 0 {\n",
            "        let z = 0;\n",
            "        z\n",
            "    } else {\n",
            "        1\n",
            "    }\n",
            "}\n",
            "pub fn run_cb(f: impl FnOnce(&str) -> i32 + Send + 'static) -> impl Fn(i32) -> i32 {\n",
            "    let pairs = [(1, 2), (3, 4)];\n",
            "    let _ = pairs.iter().find(|(a, _)| *a == 1);\n",
            "    let _ = pairs.iter().map(|&(a, b)| a + b);\n",
            "    let _ = |x: Option<i32>, &y: &i32| x.unwrap_or(0) + y;\n",
            "    let _ = |x: Option<i32>, &mut y: &mut i32| x.unwrap_or(0) + y;\n",
            "    let _ = |x: Option<i32>, &y| x.unwrap_or(0) + y;\n",
            "    let _ = |x: Option<i32>, (a, b): (i32, i32)| x.unwrap_or(0) + a + b;\n",
            "    let _ = |x: Option<i32>, (a, b)| x.unwrap_or(0) + a + b;\n",
            "    let _ = |x: Option<i32>, Reverse(y)| x.unwrap_or(0) + y;\n",
            "    let _ = |x: Option<i32>, Y| x.unwrap_or(0) + Y;\n",
            "    let _ = |x: Result<i32, String>| x.unwrap_or(0);\n",
            "    let _ = |x: Option<Result<i32, String>>| x;\n",
            "    let _ = |x: Option<(Option<i32>, String)>| x;\n",
            "    let _ = |x: (Result<i32, String>, bool)| x.0.unwrap_or(0);\n",
            "    let _ = |x: (Option<i32>, String)| x.0.unwrap_or(0);\n",
            "    let _ = |x: (Vec<i32>, bool)| x.0.len();\n",
            "    let _ = |x: Result<i32, &i32>| x.unwrap_or(0);\n",
            "    let _ = f(\"hi\");\n",
            "    move |v| v + 1\n",
            "}\n",
            "pub fn run(f: impl Fn(Vec<i32>, String) -> i32) -> i32 {\n",
            "    return f(Vec::new(), String::new());\n",
            "}\n",
            "pub fn run2(f: impl Fn(Result<i32, String>, bool) -> i32) -> i32 {\n",
            "    return f(Ok(1), true);\n",
            "}\n",
            "pub fn run3(f: impl Fn((Option<i32>, String), bool) -> i32) -> i32 {\n",
            "    return f((Some(1), String::new()), true);\n",
            "}\n",
        );

        let vr1 = Unlowerer::new().unlower(rs);
        assert!(vr1.is_ok(), "wave3 unlower failed: {vr1:?}");
        if let Ok(vr1) = vr1 {
            assert!(vr1.contains("Public Module helper\n"), "vr:\n{vr1}");
            assert!(
                vr1.contains("Public(Crate) Module `module`\n"),
                "vr:\n{vr1}"
            );
            assert!(
                vr1.contains("Impl FnOnce(Borrow str) Returns i32 + Send + Lifetime static"),
                "vr:\n{vr1}"
            );
            assert!(
                vr1.contains("Returns Impl Fn(i32) Returns i32"),
                "vr:\n{vr1}"
            );

            let parsed1 = vr_syntax::parse(&vr1);
            assert!(
                parsed1.diagnostics.is_empty(),
                "wave3 re-parse failed: {:?}\nVR:\n{vr1}",
                parsed1.diagnostics
            );
            let vr_fmt = crate::Formatter::new().format_module(&parsed1.module);
            assert_eq!(vr1, vr_fmt, "R2 idempotence failed");

            let lowered1 = Lowerer::new().lower_module(&vr1, &parsed1.module);
            assert!(lowered1.is_ok(), "wave3 lower failed: {lowered1:?}");
            if let Ok(out1) = lowered1 {
                assert!(
                    out1.rs_source.contains("|x: Result<i32, String>|"),
                    "corrupted Result<i32, String> in closure:\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("|x: Option<Result<i32, String>>|"),
                    "corrupted Option<Result<i32, String>> in closure:\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("|x: (Result<i32, String>, bool)|"),
                    "corrupted (Result<i32, String>, bool) in closure:\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("|x: (Option<i32>, String)|"),
                    "corrupted (Option<i32>, String) in closure:\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("|x: (Vec<i32>, bool)|"),
                    "corrupted (Vec<i32>, bool) in closure:\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("|x: Result<i32, &i32>|"),
                    "corrupted Result<i32, &i32> in closure:\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source
                        .contains("pub fn run(f: impl Fn(Vec<i32>, String) -> i32) -> i32"),
                    "corrupted impl Fn(Vec<i32>, String):\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("|x: Option<i32>, Reverse(y)|"),
                    "corrupted Reverse(y) in closure:\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("|x: Option<i32>, Y|"),
                    "corrupted uppercase Y in closure:\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source
                        .contains("|x: Option<(Option<i32>, String)>|"),
                    "corrupted Option<(Option<i32>, String)> in closure:\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains(
                        "pub fn run2(f: impl Fn(Result<i32, String>, bool) -> i32) -> i32"
                    ),
                    "corrupted impl Fn(Result<i32, String>, bool):\n{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains(
                        "pub fn run3(f: impl Fn((Option<i32>, String), bool) -> i32) -> i32"
                    ),
                    "corrupted impl Fn((Option<i32>, String), bool):\n{}",
                    out1.rs_source
                );
                assert!(
                    !out1.rs_source.contains("(Result<i32>, String)"),
                    "unexpected tuple corruption:\n{}",
                    out1.rs_source
                );
                let vr2 = Unlowerer::new().unlower(&out1.rs_source);
                assert!(vr2.is_ok(), "second wave3 unlower failed: {vr2:?}");
                if let Ok(vr2) = vr2 {
                    let parsed2 = vr_syntax::parse(&vr2);
                    assert!(parsed2.diagnostics.is_empty());
                    if let Ok(out2) = Lowerer::new().lower_module(&vr2, &parsed2.module) {
                        assert_eq!(out2.rs_source, out1.rs_source, "R3 stability failed");
                    }
                }
            }
        }

        // Fail-closed Wave 3 checks:
        for (bad, expected_tok) in [
            ("fn f() { mod inner {} }\n", "mod"),
            ("fn f() { mod inner; }\n", "mod"),
            ("fn f() { let _ = |ref x| x; }\n", "ref"),
            ("fn f(x: i32) -> i32 { if x > 0 { 1 } }\n", "if x > 0 { 1 }"),
            (
                "fn f(x: i32) -> i32 { if x > 0 { if x > 1 { 1 } else { 2 } } else { 3 } }\n",
                "1",
            ),
            (
                "fn f(x: i32) -> i32 { match x { 0 => loop { break 1; }, _ => 3 } }\n",
                "loop",
            ),
            ("pub struct S { pub f: impl Send }\n", "impl"),
            ("pub fn f() -> Option<impl Send> { return None; }\n", "impl"),
            ("pub fn f(x: impl 'static) {}\n", "impl 'static"),
            ("pub fn f(x: impl Send + '_) {}\n", "'_"),
            ("pub fn f(x: impl Send + 'static + 'static) {}\n", "'static"),
            ("pub fn f(x: impl std::ops::FnOnce(i32)) {}\n", "("),
            (
                "pub fn bad<'static>(x: &'static str) -> &'static str { return x; }\n",
                "'static",
            ),
        ] {
            let err = Unlowerer::new().unlower(bad);
            assert!(
                matches!(
                    err,
                    Err(UnlowerError { ref diagnostics })
                        if diagnostics[0].code.as_deref() == Some("VR3001")
                            && diagnostics[0].spans.first().and_then(|s| bad.get(s.span.start..s.span.end))
                                == Some(expected_tok)
                ),
                "expected VR3001 at `{expected_tok}` for `{bad}`, got: {err:?}"
            );
        }
    }

    #[test]
    fn wave4a_review_regressions_r2_and_r3_roundtrip() {
        let rs = concat!(
            "pub struct S { pub ok: bool }\n",
            "pub fn regressions(\n",
            "    opt: Option<u32>,\n",
            "    mut acc: u32,\n",
            "    a: bool,\n",
            "    b: bool,\n",
            "    _: i32,\n",
            "    &r: &i32,\n",
            "    (p, q): (i32, i32),\n",
            ") -> i32 {\n",
            "    let nested_if = if a { if b { 1 } else { 2 } } else { 3 };\n",
            "    let else_nested = if a { 1 } else { if b { 2 } else { 3 } };\n",
            "    let f_if = |x: bool| -> i32 { if x { 1 } else { 2 } };\n",
            "    let f_match = |v: i32| -> i32 { match v { 0 => 1, _ => 2 } };\n",
            "    let f_inferred_if_ret = |c: bool| {\n",
            "        let _ = if c { return 1; } else { 2 };\n",
            "        return 0;\n",
            "    };\n",
            "    let f_sub_with_inner_closure = || {\n",
            "        let _ = |x: i32| { return x; };\n",
            "    };\n",
            "    match r {\n",
            "        0 => {\n",
            "            acc &= 0xFF;\n",
            "            acc |= 0x01;\n",
            "            acc ^= 0x02;\n",
            "            acc <<= 1;\n",
            "            acc >>= 1;\n",
            "        }\n",
            "        _ => {}\n",
            "    };\n",
            "    let Some(v) = (if a { Some(1) } else { None }) else {\n",
            "        return 0;\n",
            "    };\n",
            "    if (S { ok: true }.ok || false) && let Some(u) = opt {\n",
            "        let _ = u;\n",
            "    }\n",
            "    {\n",
            "        let scoped = acc;\n",
            "        let _ = scoped;\n",
            "    }\n",
            "    f_sub_with_inner_closure();\n",
            "    return nested_if + else_nested + f_if(a) + f_match(p + q) + f_inferred_if_ret(b) + v;\n",
            "}\n",
        );

        let vr1 = Unlowerer::new().unlower(rs);
        assert!(vr1.is_ok(), "unlower failed: {vr1:?}");
        let Ok(vr1) = vr1 else {
            return;
        };
        // Verify R2 formatter idempotence
        let parsed1 = vr_syntax::parse(&vr1);
        assert!(
            parsed1.diagnostics.is_empty(),
            "re-parse failed: {:?}\nvr:\n{vr1}",
            parsed1.diagnostics
        );
        let vr2 = Formatter::new().format_module(&parsed1.module);
        assert_eq!(vr1, vr2, "R2 formatter idempotence failed");

        // Verify inferred closure classification (R1 #4):
        assert!(
            vr1.contains("Dim f_inferred_if_ret = Function(c: bool)"),
            "expected Function closure for return inside value If:\n{vr1}"
        );
        assert!(
            vr1.contains("Dim f_sub_with_inner_closure = Sub()"),
            "expected Sub closure when only inner closure returns value:\n{vr1}"
        );

        // Verify R3 byte-exact lowering round-trip
        let lowered1 = Lowerer::new().lower_module(&vr1, &parsed1.module);
        assert!(lowered1.is_ok(), "lower1 failed: {lowered1:?}");
        let Ok(out1) = lowered1 else {
            return;
        };
        assert!(
            out1.rs_source
                .contains("let Some(v) = (if a { Some(1) } else { None }) else {"),
            "expected parenthesized if initializer in let-else:\n{}",
            out1.rs_source
        );
        let vr3 = Unlowerer::new().unlower(&out1.rs_source);
        assert!(vr3.is_ok(), "re-unlower failed: {vr3:?}");
        let Ok(vr3) = vr3 else {
            return;
        };
        let parsed3 = vr_syntax::parse(&vr3);
        assert!(parsed3.diagnostics.is_empty());
        let lowered2 = Lowerer::new().lower_module(&vr3, &parsed3.module);
        assert!(lowered2.is_ok());
        if let Ok(out2) = lowered2 {
            assert_eq!(out1.rs_source, out2.rs_source, "R3 round-trip mismatch");
        }
    }

    #[test]
    fn wave4b_value_match_block_uninit_dim_turbofish_struct_update_and_polish() {
        let rs = concat!(
            "pub struct Opts { pub a: i32, pub b: i32 }\n",
            "pub const K: i32 = { let x = 1; x + 2 };\n",
            "pub fn wave4b(s: &str, opt: Option<i32>, base: Opts) -> i32 {\n",
            "    let deferred: i32;\n",
            "    deferred = s.parse::<i32>().unwrap_or(0);\n",
            "    let v = Vec::<Option<i32>>::new();\n",
            "    let _ = v;\n",
            "    let m = match opt {\n",
            "        Some(n) => {\n",
            "            let doubled = n * 2;\n",
            "            doubled\n",
            "        }\n",
            "        None => match deferred {\n",
            "            0 => 1,\n",
            "            other => other,\n",
            "        },\n",
            "    };\n",
            "    let blk = 'b: {\n",
            "        if m > 10 {\n",
            "            break 'b m;\n",
            "        }\n",
            "        m + K\n",
            "    };\n",
            "    let Some(z) = (match blk { 0 => None, x => Some(x) }) else {\n",
            "        return 0;\n",
            "    };\n",
            "    let Some(w) = ({ Some(z) }) else {\n",
            "        return 0;\n",
            "    };\n",
            "    let _ = &Opts { a: w, ..base };\n",
            "    let f_match_tail = |x: i32| {\n",
            "        match x {\n",
            "            0 => 1,\n",
            "            _ => 2,\n",
            "        }\n",
            "    };\n",
            "    thread_local! {\n",
            "        static X: i32 = 1;\n",
            "    }\n",
            "    return f_match_tail(w);\n",
            "}\n",
        );

        let vr1 = Unlowerer::new().unlower(rs);
        assert!(vr1.is_ok(), "unlower failed: {vr1:?}");
        let Ok(vr1) = vr1 else {
            return;
        };
        let parsed1 = vr_syntax::parse(&vr1);
        assert!(
            parsed1.diagnostics.is_empty(),
            "re-parse failed: {:?}\nvr:\n{vr1}",
            parsed1.diagnostics
        );
        let vr2 = Formatter::new().format_module(&parsed1.module);
        assert_eq!(vr1, vr2, "R2 formatter idempotence failed");

        let lowered1 = Lowerer::new().lower_module(&vr1, &parsed1.module);
        assert!(lowered1.is_ok(), "lower1 failed: {lowered1:?}");
        let Ok(out1) = lowered1 else {
            return;
        };
        assert!(
            !out1
                .rs_source
                .contains("thread_local! {\n        static X: i32 = 1;\n    };"),
            "brace macro statement must not have trailing semicolon:\n{}",
            out1.rs_source
        );
        let vr3 = Unlowerer::new().unlower(&out1.rs_source);
        assert!(vr3.is_ok(), "re-unlower failed: {vr3:?}");
        let Ok(vr3) = vr3 else {
            return;
        };
        let parsed3 = vr_syntax::parse(&vr3);
        assert!(parsed3.diagnostics.is_empty());
        let lowered2 = Lowerer::new().lower_module(&vr3, &parsed3.module);
        assert!(lowered2.is_ok());
        if let Ok(out2) = lowered2 {
            assert_eq!(out1.rs_source, out2.rs_source, "R3 round-trip mismatch");
        }

        // Fail-closed checks: non-ident uninit let, mixed bare return inside yield_expr of inferred closure,
        // and statement-position compound match arm tail (R1 #4).
        for bad in [
            "fn bad_uninit() { let (a, b): (i32, i32); }\n",
            "fn bad_mixed_yield(c: bool) { let _ = || { if c { return; } else { 1 } }; }\n",
            "fn bad_stmt_match_tail(x: i32) { match x { 0 => { let y = 1; y } _ => {} }; }\n",
        ] {
            assert!(
                Unlowerer::new().unlower(bad).is_err(),
                "expected VR3001 for: {bad}"
            );
        }

        // PR 4b R1+R2 regression round-trip: brace-macro tails, nested tail blocks/if/match in compound arms & fns,
        // and Borrow Match in let-else without unused double parens.
        let reg_rs = concat!(
            "pub fn pr4b_regressions(flag: bool, x: i32) -> i32 {\n",
            "    let make_vec = || {\n",
            "        vec! { 1, 2, 3 }\n",
            "    };\n",
            "    let v = if flag {\n",
            "        vec! { 1 }\n",
            "    } else {\n",
            "        vec! { 2 }\n",
            "    };\n",
            "    let m = match x {\n",
            "        0 => {\n",
            "            let a = 1;\n",
            "            if flag { a } else { 2 }\n",
            "        }\n",
            "        1 => {\n",
            "            let a = 2;\n",
            "            'inner: {\n",
            "                if flag {\n",
            "                    break 'inner a;\n",
            "                }\n",
            "                3\n",
            "            }\n",
            "        }\n",
            "        2 => {\n",
            "            vec! { 4 }\n",
            "            .len() as i32\n",
            "        }\n",
            "        _ => {\n",
            "            let _ = 0;\n",
            "            {\n",
            "                4\n",
            "            }\n",
            "        }\n",
            "    };\n",
            "    let _ = (make_vec(), v);\n",
            "    let Some(&n) = &(match m { 0 => None, k => Some(k) }) else {\n",
            "        return 0;\n",
            "    };\n",
            "    {\n",
            "        n + 1\n",
            "    }\n",
            "}\n",
        );
        let reg_vr1 = Unlowerer::new().unlower(reg_rs);
        assert!(
            reg_vr1.is_ok(),
            "pr4b_regressions unlower failed: {reg_vr1:?}"
        );
        if let Ok(reg_vr1) = reg_vr1 {
            assert!(
                reg_vr1.contains("Dim make_vec = Function()"),
                "brace-macro tail closure must be Function, not Sub:\n{reg_vr1}"
            );
            let p1 = vr_syntax::parse(&reg_vr1);
            assert!(
                p1.diagnostics.is_empty(),
                "re-parse failed: {:?}",
                p1.diagnostics
            );
            assert_eq!(
                reg_vr1,
                Formatter::new().format_module(&p1.module),
                "R2 failed"
            );
            let l1 = Lowerer::new().lower_module(&reg_vr1, &p1.module);
            assert!(l1.is_ok(), "lower1 failed: {l1:?}");
            if let Ok(out1) = l1 {
                assert!(
                    !out1.rs_source.contains("(&(match"),
                    "must not emit redundant double parens on Borrow Match in let-else:\n{}",
                    out1.rs_source
                );
                let reg_vr2 = Unlowerer::new().unlower(&out1.rs_source);
                assert!(reg_vr2.is_ok(), "re-unlower failed: {reg_vr2:?}");
                if let Ok(reg_vr2) = reg_vr2 {
                    let p2 = vr_syntax::parse(&reg_vr2);
                    assert!(p2.diagnostics.is_empty());
                    if let Ok(out2) = Lowerer::new().lower_module(&reg_vr2, &p2.module) {
                        assert_eq!(out1.rs_source, out2.rs_source, "R3 mismatch");
                    }
                }
            }
        }
    }

    #[test]
    fn wave4c_types_local_items_inline_mod_and_assoc_binding_r2_r3() {
        let rs = concat!(
            "pub const BITS: usize = 3;\n",
            "pub const BASE: usize = 4;\n",
            "pub type ErrorCallback = Box<dyn FnMut(&'static str, i32, Vec<String>)>;\n",
            "pub type Pair<T: Clone> = (T, T);\n",
            "pub struct Slots { pub data: [u8; 1 << BITS], pub extra: [u8; BASE + 1] }\n",
            "impl Slots {\n",
            "    pub const fn new() -> Self {\n",
            "        return Self { data: [0; 1 << BITS], extra: [1; BASE + 1] };\n",
            "    }\n",
            "    pub const fn touch() {}\n",
            "}\n",
            "pub const fn shift_len() -> usize { return 1 << BITS; }\n",
            "pub fn diverge() -> ! { panic!(\"boom\"); }\n",
            "pub fn collect<T: Clone + Default, S: AsRef<str>>(\n",
            "    name: S,\n",
            "    items: impl IntoIterator<Item = T>,\n",
            "    cb: Option<&mut dyn FnMut(i32)>,\n",
            ") -> Vec<T> {\n",
            "    use std::vec::Vec as V;\n",
            "    const LIMIT: usize = 4;\n",
            "    static TAG: &'static str = \"ok\";\n",
            "    let _ = (name.as_ref(), LIMIT, TAG);\n",
            "    if let Some(f) = cb {\n",
            "        f(1);\n",
            "    }\n",
            "    let mut out = V::new();\n",
            "    for item in items {\n",
            "        out.push(item.clone());\n",
            "    }\n",
            "    let tuple = (1, 2, 3);\n",
            "    let (first, ..) = tuple;\n",
            "    let _ = first;\n",
            "    return out;\n",
            "}\n",
            "pub mod inner {\n",
            "    pub fn ping() -> i32 { return 42; }\n",
            "}\n",
        );
        let vr1 = Unlowerer::new().unlower(rs);
        assert!(vr1.is_ok(), "wave4c unlower failed: {vr1:?}");
        if let Ok(vr1) = vr1 {
            assert!(
                vr1.contains("Public Type ErrorCallback = Box Of Dyn FnMut("),
                "{vr1}"
            );
            assert!(
                vr1.contains("Public Const Function new() Returns Self"),
                "{vr1}"
            );
            assert!(vr1.contains("Public Const Sub touch()"), "{vr1}");
            assert!(vr1.contains("Returns !"), "{vr1}");
            assert!(
                vr1.contains("Where T Implements Clone + Default, S Implements AsRef Of str"),
                "{vr1}"
            );
            assert!(
                vr1.contains("items: Impl IntoIterator Of Item = T"),
                "{vr1}"
            );
            assert!(vr1.contains("Public Module inner Block"), "{vr1}");
            assert!(vr1.contains("End Module"), "{vr1}");

            let p1 = vr_syntax::parse(&vr1);
            assert!(
                p1.diagnostics.is_empty(),
                "wave4c re-parse failed: {:?}",
                p1.diagnostics
            );
            assert_eq!(
                vr1,
                Formatter::new().format_module(&p1.module),
                "wave4c R2 failed"
            );
            let l1 = Lowerer::new().lower_module(&vr1, &p1.module);
            assert!(l1.is_ok(), "wave4c lower1 failed: {l1:?}");
            if let Ok(out1) = l1 {
                let vr2 = Unlowerer::new().unlower(&out1.rs_source);
                assert!(vr2.is_ok(), "wave4c re-unlower failed: {vr2:?}");
                if let Ok(vr2) = vr2 {
                    let p2 = vr_syntax::parse(&vr2);
                    assert!(p2.diagnostics.is_empty());
                    if let Ok(out2) = Lowerer::new().lower_module(&vr2, &p2.module) {
                        assert_eq!(out1.rs_source, out2.rs_source, "wave4c R3 mismatch");
                    }
                }
            }
        }

        // Fail-closed checks for Wave 4c boundaries
        for (bad, tok) in [
            (
                "pub fn f(d: &dyn for<'a> Fn(&'a str)) { let _ = d; }\n",
                "for",
            ),
            ("pub fn f(d: &dyn Send + ?Sized) { let _ = d; }\n", "?"),
            ("pub fn f<T: ?Sized>() {}\n", "?"),
            ("pub fn f<T: for<'a> Fn(&'a str)>() {}\n", "for"),
            ("pub const async fn f() {}\n", "const"),
            ("pub fn outer() { mod inner {} }\n", "mod"),
        ] {
            let err = Unlowerer::new().unlower(bad);
            assert!(
                matches!(
                    err,
                    Err(UnlowerError { ref diagnostics })
                        if diagnostics[0].code.as_deref() == Some("VR3001")
                            && diagnostics[0].spans.first().and_then(|s| bad.get(s.span.start..s.span.end))
                                == Some(tok)
                ),
                "expected VR3001 at `{tok}` for `{bad}`, got: {err:?}"
            );
        }
    }

    #[test]
    fn wave4c_review_regressions_r2_and_r3() {
        let rs = concat!(
            "#[allow(type_alias_bounds)]\n",
            "pub type Foo<T: AsRef<str>> = Vec<T>;\n",
            "#[allow(type_alias_bounds)]\n",
            "pub type IterAlias<T: Iterator<Item = i32>> = Vec<T>;\n",
            "pub static X: &'static dyn AsRef<str> = &\"hi\";\n",
            "pub fn eq_and_dyn_commas(\n",
            "    a: (Box<dyn Iterator<Item = i32>>, i32),\n",
            "    b: Result<Box<dyn Iterator<Item = i32>>, String>,\n",
            "    c: (Box<dyn FnMut(i32) -> Option<i32>>, i32),\n",
            ") {\n",
            "    let _x: Box<dyn AsRef<str>> = Box::new(String::new());\n",
            "    let _y: Box<dyn Iterator<Item = i32>> = a.0;\n",
            "    let _ = (a.1, b, c);\n",
            "}\n",
            "pub fn rest_patterns(e: E, p: crate::Pair, o: Option<i32>) {\n",
            "    match e {\n",
            "        E::V(a, ..) => { let _ = a; }\n",
            "    }\n",
            "    match p {\n",
            "        crate::Pair::Two(a, ..) => { let _ = a; }\n",
            "    }\n",
            "    if let Some(..) = o {\n",
            "        let _ = 1;\n",
            "    }\n",
            "}\n",
            "pub fn unit_match_in_non_tail_if(x: i32) -> i32 {\n",
            "    if x > 0 {\n",
            "        match x {\n",
            "            1 => (),\n",
            "            _ => (),\n",
            "        }\n",
            "    }\n",
            "    if x > 1 {\n",
            "        match x {\n",
            "            2 => (),\n",
            "            _ => (),\n",
            "        }\n",
            "    } else {\n",
            "        match x {\n",
            "            _ => (),\n",
            "        }\n",
            "    }\n",
            "    return x;\n",
            "}\n",
            "pub mod nested {\n",
            "    pub enum Kind {\n",
            "        A,\n",
            "    }\n",
            "    pub trait Ping {\n",
            "        fn ping(&self);\n",
            "    }\n",
            "    impl Ping for Kind {\n",
            "        fn ping(&self) {}\n",
            "    }\n",
            "}\n",
        );

        let vr1 = Unlowerer::new().unlower(rs);
        assert!(vr1.is_ok(), "wave4c regressions unlower failed: {vr1:?}");
        if let Ok(vr1) = vr1 {
            // Verify indentation inside inline Module (R1 #5)
            assert!(
                vr1.contains("    Public Enum Kind\n        A\n    End Enum\n"),
                "enum inside inline mod must be indented:\n{vr1}"
            );
            assert!(
                vr1.contains(
                    "    Public Trait Ping\n        Sub ping(Borrow self)\n    End Trait\n"
                ),
                "trait inside inline mod must be indented:\n{vr1}"
            );
            assert!(
                vr1.contains(
                    "    Impl Ping For Kind\n        Sub ping(Borrow self)\n        End Sub\n    End Impl\n"
                ),
                "impl inside inline mod must be indented:\n{vr1}"
            );

            let p1 = vr_syntax::parse(&vr1);
            assert!(
                p1.diagnostics.is_empty(),
                "wave4c regressions re-parse failed: {:?}\n--- VR ---\n{vr1}",
                p1.diagnostics
            );
            assert_eq!(
                vr1,
                Formatter::new().format_module(&p1.module),
                "wave4c regressions R2 failed"
            );
            let l1 = Lowerer::new().lower_module(&vr1, &p1.module);
            assert!(l1.is_ok(), "wave4c regressions lower1 failed: {l1:?}");
            if let Ok(out1) = l1 {
                let vr2 = Unlowerer::new().unlower(&out1.rs_source);
                assert!(vr2.is_ok(), "wave4c regressions re-unlower failed: {vr2:?}");
                if let Ok(vr2) = vr2 {
                    let p2 = vr_syntax::parse(&vr2);
                    assert!(
                        p2.diagnostics.is_empty(),
                        "re-parse2 failed: {:?}",
                        p2.diagnostics
                    );
                    if let Ok(out2) = Lowerer::new().lower_module(&vr2, &p2.module) {
                        assert_eq!(
                            out1.rs_source, out2.rs_source,
                            "wave4c regressions R3 mismatch"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn security_hardening_all_unlower_and_roundtrip_regressions() {
        // VR-C1: multi-byte UTF-8 char literal inside macro round-trips cleanly
        let c1_rs = "pub fn f() -> String {\n    return format!(\"{}{}\", '\u{03b1}', ')');\n}\n";
        let c1_vr = Unlowerer::new().unlower(c1_rs);
        assert!(c1_vr.is_ok(), "VR-C1 unlower failed: {c1_vr:?}");
        if let Ok(vr) = c1_vr {
            let parsed = vr_syntax::parse(&vr);
            assert!(
                parsed.diagnostics.is_empty(),
                "VR-C1 parse failed: {:?}",
                parsed.diagnostics
            );
            let lowered = Lowerer::new().lower_module(&vr, &parsed.module);
            assert!(lowered.is_ok(), "VR-C1 lower failed: {lowered:?}");
        }

        // VR-H1: d=28 nested match inside closure must complete in < 200ms (linear time)
        let mut h1_rs = String::from("fn f(x: i32) {\n    let _ = || {\n");
        for _ in 0..28 {
            h1_rs.push_str("match x { _ => { ");
        }
        h1_rs.push_str("a();");
        for _ in 0..28 {
            h1_rs.push_str(" } } a();");
        }
        h1_rs.push_str(" 1 };\n}\n");
        let t0 = std::time::Instant::now();
        let h1_res = Unlowerer::new().unlower(&h1_rs);
        let elapsed = t0.elapsed();
        assert!(
            elapsed < std::time::Duration::from_millis(200),
            "VR-H1 exponential backtracking detected: took {elapsed:?}"
        );
        assert!(
            h1_res.is_ok(),
            "VR-H1 d=28 match unlower failed: {h1_res:?}"
        );

        // VR-H2: 5000x nested `if` and 10k `+` / `?` / `as i32` chains must return VR3001 without stack overflow
        let mut if_rs = String::from("fn deep() -> i32 { ");
        for _ in 0..5000 {
            if_rs.push_str("if ");
        }
        if_rs.push_str("true { 1 } else { 2 } }\n");
        assert!(Unlowerer::new().unlower(&if_rs).is_err());

        let mut add_rs = String::from("fn chain() -> i32 { return 1");
        for _ in 0..10_000 {
            add_rs.push_str(" + 1");
        }
        add_rs.push_str("; }\n");
        assert!(Unlowerer::new().unlower(&add_rs).is_err());

        let mut try_rs = String::from("fn chain(x: i32) -> i32 { return x");
        for _ in 0..10_000 {
            try_rs.push('?');
        }
        try_rs.push_str("; }\n");
        assert!(Unlowerer::new().unlower(&try_rs).is_err());

        let mut cast_rs = String::from("fn chain(x: i32) -> i32 { return x");
        for _ in 0..10_000 {
            cast_rs.push_str(" as i32");
        }
        cast_rs.push_str("; }\n");
        assert!(Unlowerer::new().unlower(&cast_rs).is_err());

        // VR-H3: unsafe/*const inside opaque macro, use ...::asm alias, and #[no_mangle] fail closed
        for bad in [
            "fn f() { let _ = vec![unsafe { *(0x1 as *const u8) }]; }\n",
            "use core::arch::asm as a;\n",
            "#[no_mangle]\npub fn f() {}\n",
        ] {
            assert!(
                Unlowerer::new().unlower(bad).is_err(),
                "VR-H3 expected VR3001 for: {bad}"
            );
        }

        // VR-H4: preserve #[cfg(...)] on use declarations and associated types
        let h4_rs = concat!(
            "#[cfg(feature = \"privileged\")]\n",
            "use crate::admin::sudo;\n",
            "pub trait T {\n",
            "    #[cfg(target_os = \"linux\")]\n",
            "    type Handle;\n",
            "}\n",
            "impl T for () {\n",
            "    #[cfg(target_os = \"linux\")]\n",
            "    type Handle = i32;\n",
            "}\n",
        );
        let h4_vr = Unlowerer::new().unlower(h4_rs);
        assert!(h4_vr.is_ok(), "VR-H4 unlower failed: {h4_vr:?}");
        if let Ok(vr) = h4_vr {
            assert!(
                vr.contains("#[cfg(feature = \"privileged\")]\nUse crate::admin::sudo"),
                "{vr}"
            );
            assert!(
                vr.contains("#[cfg(target_os = \"linux\")]\n    Type Handle"),
                "{vr}"
            );
            let p = vr_syntax::parse(&vr);
            assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
            if let Ok(out) = Lowerer::new().lower_module(&vr, &p.module) {
                assert!(
                    out.rs_source
                        .contains("#[cfg(feature = \"privileged\")]\nuse crate::admin::sudo;")
                );
                assert!(
                    out.rs_source
                        .contains("#[cfg(target_os = \"linux\")]\n    type Handle;")
                );
                assert!(
                    out.rs_source
                        .contains("#[cfg(target_os = \"linux\")]\n    type Handle = i32;")
                );
            }
        }

        // VR-H5: Using Borrow precedence in both directions
        let h5_rs = "fn f(a: i32, b: i32) {\n    {\n        let r = &a + b;\n        let _ = r;\n    }\n}\n";
        let h5_vr = Unlowerer::new().unlower(h5_rs);
        assert!(h5_vr.is_ok(), "VR-H5 unlower failed: {h5_vr:?}");
        if let Ok(vr) = h5_vr {
            assert!(
                !vr.contains("Using Borrow"),
                "must NOT misclassify &a + b as Using Borrow:\n{vr}"
            );
            assert!(vr.contains("Dim r = Borrow a + b"), "{vr}");
        }
        let h5_vr_in = "Sub f(a: i32, b: i32)\n    Using Borrow r = a + b\n        Dim _ = r\n    End Using\nEnd Sub\n";
        let h5_p = vr_syntax::parse(h5_vr_in);
        assert!(h5_p.diagnostics.is_empty());
        if let Ok(out) = Lowerer::new().lower_module(h5_vr_in, &h5_p.module) {
            assert!(
                out.rs_source.contains("let r = &(a + b);"),
                "{}",
                out.rs_source
            );
        }

        // VR-H6: Expr::Spawn inside Range, Binary, and Borrow preserves AST semantics
        let h6_rs = concat!(
            "fn f(w: i32) {\n",
            "    let _a = std::thread::spawn(|| 1)..;\n",
            "    let _b = std::thread::spawn(|| 1) == w;\n",
            "    let _c = &std::thread::spawn(|| 1);\n",
            "}\n",
        );
        let h6_vr = Unlowerer::new().unlower(h6_rs);
        assert!(h6_vr.is_ok(), "VR-H6 unlower failed: {h6_vr:?}");
        if let Ok(vr) = h6_vr {
            assert!(vr.contains("(Spawn Function() => 1).."), "{vr}");
            assert!(vr.contains("(Spawn Function() => 1) == w"), "{vr}");
            assert!(vr.contains("Borrow (Spawn Function() => 1)"), "{vr}");
            let p = vr_syntax::parse(&vr);
            assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
            assert_eq!(
                vr,
                Formatter::new().format_module(&p.module),
                "VR-H6 R2 failed"
            );
        }

        // VR-M2 + VR-M3 + VR-M7 (block doc comment)
        let m_rs = concat!(
            "/** preserved block doc */\n",
            "pub fn m_checks(x: &&i32, a: u32, b: u32) {\n",
            "    let _s = (a as u32) << 1;\n",
            "    let _r = &&a;\n",
            "    end::println!(\"hi\");\n",
            "    r#match::println!(\"hi\");\n",
            "    end!(\"hi\");\n",
            "    vec! { 1, 2, 3 };\n",
            "    let _ = (x, b);\n",
            "}\n",
        );
        let m_vr = Unlowerer::new().unlower(m_rs);
        assert!(m_vr.is_ok(), "VR-M2/M3/M7 unlower failed: {m_vr:?}");
        if let Ok(vr) = m_vr {
            assert!(
                vr.contains("/// preserved block doc"),
                "block doc must be preserved:\n{vr}"
            );
            assert!(vr.contains("Borrow Borrow i32"), "{vr}");
            assert!(vr.contains("Borrow Borrow a"), "{vr}");
            assert!(vr.contains("`end`::println!(\"hi\")"), "{vr}");
            assert!(vr.contains("`match`::println!(\"hi\")"), "{vr}");
            assert!(vr.contains("`end`!(\"hi\")"), "{vr}");
            let p = vr_syntax::parse(&vr);
            assert!(p.diagnostics.is_empty(), "{:?}\n{vr}", p.diagnostics);
            assert_eq!(
                vr,
                Formatter::new().format_module(&p.module),
                "VR-M2/M3/M7 R2 failed"
            );
            if let Ok(out1) = Lowerer::new().lower_module(&vr, &p.module) {
                assert!(
                    out1.rs_source.contains("end::println!(\"hi\");"),
                    "{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("r#match::println!(\"hi\");"),
                    "{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("end!(\"hi\");"),
                    "{}",
                    out1.rs_source
                );
                let vr2 = Unlowerer::new().unlower(&out1.rs_source);
                assert!(vr2.is_ok(), "R3 re-unlower failed: {vr2:?}");
                if let Ok(vr2) = vr2 {
                    let p2 = vr_syntax::parse(&vr2);
                    assert!(p2.diagnostics.is_empty());
                    if let Ok(out2) = Lowerer::new().lower_module(&vr2, &p2.module) {
                        assert_eq!(out1.rs_source, out2.rs_source, "R3 mismatch");
                    }
                }
            }
        }
    }

    #[test]
    fn security_hardening_cstr_raw_ident_asm_alias_mid_r_and_local_use_docs_unlower() {
        // 1-3: C-string bypass, r# raw-ident bypass, and inline-asm alias inside opaque macro
        for payload in [
            "fn f() { let _ = vec![{ let _ = cr#\"\\\"#; unsafe { *(0x1 as *const u8) }; let _ = cr#\"\\\"#; 0u8 }]; }\n",
            "#[custom(cr#\"\\\"# no_mangle unsafe extern cr#\"\\\"#)]\nfn f() {}\n",
            "#[r#no_mangle]\npub fn f() {}\n",
            "#[r#export_name = \"evil\"]\npub fn f() {}\n",
            "fn f() { core::arch::r#asm!(\"nop\"); }\n",
            "fn f() { let _ = vec![core::arch::r#asm!(\"nop\")]; }\n",
            "fn f() { println!(\"{}\", { use core::arch::asm as a; let _ = 1; 1 }); }\n",
        ] {
            let res = Unlowerer::new().unlower(payload);
            assert!(
                res.is_err(),
                "expected VR3001 fail-closed for payload:\n{payload}"
            );
        }

        // 4: Mid-identifier 'r' before quote inside opaque macro must not trigger raw-string scan:
        // `bar"\""` is valid and round-trips; `bar"\"` is unterminated and fails closed.
        let mid_r_rs = "fn f() {\n    let _ = stringify!(bar\"\\\"\");\n}\n";
        let mid_r_vr = Unlowerer::new().unlower(mid_r_rs);
        assert!(
            mid_r_vr.is_ok(),
            "mid-ident 'r' unlower failed: {mid_r_vr:?}"
        );
        if let Ok(vr) = mid_r_vr {
            let p = vr_syntax::parse(&vr);
            assert!(p.diagnostics.is_empty(), "{:?}\n{vr}", p.diagnostics);
            assert_eq!(vr, Formatter::new().format_module(&p.module));
        }
        let mid_r_unterm_rs = "fn f() {\n    let _ = stringify!(bar\"\\\");\n}\n";
        assert!(
            Unlowerer::new().unlower(mid_r_unterm_rs).is_err(),
            "expected unterminated opaque macro diagnostic for bar\"\\\""
        );

        // 5: Function-local use preserves /// doc, /** block doc */, and #[cfg(all())] through R2 + R3
        let local_use_rs = concat!(
            "fn f() {\n",
            "    /// local use doc\n",
            "    /** local block doc */\n",
            "    #[cfg(all())]\n",
            "    use std::string::String as Str;\n",
            "    let _ = Str::new();\n",
            "}\n",
        );
        let local_vr = Unlowerer::new().unlower(local_use_rs);
        assert!(
            local_vr.is_ok(),
            "local use doc+attr unlower failed: {local_vr:?}"
        );
        if let Ok(vr) = local_vr {
            assert!(vr.contains("/// local use doc"), "{vr}");
            assert!(vr.contains("/// local block doc"), "{vr}");
            assert!(vr.contains("#[cfg(all())]"), "{vr}");
            let p = vr_syntax::parse(&vr);
            assert!(p.diagnostics.is_empty(), "{:?}\n{vr}", p.diagnostics);
            assert_eq!(
                vr,
                Formatter::new().format_module(&p.module),
                "local use R2 failed"
            );
            if let Ok(out1) = Lowerer::new().lower_module(&vr, &p.module) {
                assert!(
                    out1.rs_source.contains("/// local use doc"),
                    "{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("/// local block doc"),
                    "{}",
                    out1.rs_source
                );
                assert!(
                    out1.rs_source.contains("#[cfg(all())]"),
                    "{}",
                    out1.rs_source
                );
                let vr2 = Unlowerer::new().unlower(&out1.rs_source);
                assert!(vr2.is_ok(), "local use R3 unlower failed: {vr2:?}");
                if let Ok(vr2) = vr2 {
                    let p2 = vr_syntax::parse(&vr2);
                    assert!(p2.diagnostics.is_empty(), "{:?}", p2.diagnostics);
                    if let Ok(out2) = Lowerer::new().lower_module(&vr2, &p2.module) {
                        assert_eq!(out1.rs_source, out2.rs_source, "local use R3 mismatch");
                    }
                }
            }
        }
    }

    #[test]
    fn security_hardening_bare_cr_lifetime_num_suffix_unconditional_asm_ffi_unlower() {
        // 1. Bare CR in `//` line comments must NOT terminate the comment or uncomment dead code
        let bare_cr_attack = "fn f() { let _ = vec![{\n    //\r \"\n    unsafe { *(0x1 as *const u8) };\n    //\r \"\n}]; }\n";
        assert!(
            Unlowerer::new().unlower(bare_cr_attack).is_err(),
            "expected bare-CR line comment bypass to fail closed"
        );
        let bare_cr_dead_code = "pub fn f() -> u8 {\n    // comment \r let _ = 1;\n    0\n}\n";
        let dead_vr = Unlowerer::new().unlower(bare_cr_dead_code);
        assert!(
            dead_vr.is_ok(),
            "bare-CR comment unlower failed: {dead_vr:?}"
        );
        if let Ok(vr) = dead_vr {
            assert!(
                !vr.contains("Dim _ = 1"),
                "bare CR must NOT uncomment dead code:\n{vr}"
            );
        }

        // 2-4. Lifetime before quote, numeric suffix before quote, unconditional asm & FFI in opaque macros
        for payload in [
            "fn f() { run!('r\"\\\"\" ; unsafe { *(0x1 as *const u8) } ; r#\"\"\"#); }\n",
            "#[custom('r\"\\\"\" no_mangle unsafe extern r#\"\"\"#)]\nfn f() {}\n",
            "fn f() { run!(0r\"\\\"\" ; unsafe { *(0x1 as *const u8) } ; r#\"\"\"#); }\n",
            "fn f() { println!(\"{}\", m!(global_asm)); }\n",
            "fn f() { let _ = vec![#[no_mangle] 1]; }\n",
        ] {
            assert!(
                Unlowerer::new().unlower(payload).is_err(),
                "expected fail-closed VR3001 for payload:\n{payload}"
            );
        }
    }
}
