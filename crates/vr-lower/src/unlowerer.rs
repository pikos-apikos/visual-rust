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

        let rs_if_let = "fn bad2() {\n    if let Some(x) = opt {}\n}\n";
        let res2 = Unlowerer::new().unlower(rs_if_let);
        assert!(matches!(
            res2,
            Err(UnlowerError { ref diagnostics })
                if diagnostics[0].code.as_deref() == Some("VR3001")
                    && diagnostics[0].message.contains("if let")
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
    fn rejects_non_borrow_bare_blocks_and_tail_expressions() {
        let bare = "fn f() { { let x = 1; } }\n";
        assert!(matches!(
            Unlowerer::new().unlower(bare),
            Err(UnlowerError { ref diagnostics })
                if diagnostics[0].code.as_deref() == Some("VR3001")
        ));

        let tail = "fn f() -> i32 { 42 }\n";
        assert!(matches!(
            Unlowerer::new().unlower(tail),
            Err(UnlowerError { ref diagnostics })
                if diagnostics[0].code.as_deref() == Some("VR3001")
                    && diagnostics[0].message.contains("tail")
        ));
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
    fn rejects_rust_identifiers_colliding_with_vr_keywords_at_exact_span() {
        let rs = "pub fn span_len(start: usize, end: usize) -> usize { return end - start; }\n";
        let res = Unlowerer::new().unlower(rs);
        assert!(res.is_err());
        if let Err(UnlowerError { diagnostics }) = res {
            assert_eq!(diagnostics[0].code.as_deref(), Some("VR3001"));
            assert!(diagnostics[0].message.contains("end"));
            let span = diagnostics[0].spans[0].span;
            assert_eq!(rs.get(span.start..span.end), Some("end"));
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
    fn rejects_anonymous_lifetime_in_borrow_and_type_positions() {
        let rs = "pub fn anon(x: &'_ i32) -> &i32 { return x; }\n";
        let ast_res = Unlowerer::new().unlower_to_ast(rs);
        let str_res = Unlowerer::new().unlower(rs);
        assert!(ast_res.is_err());
        assert!(str_res.is_err());
        if let Err(UnlowerError { diagnostics }) = str_res {
            assert_eq!(diagnostics[0].code.as_deref(), Some("VR3001"));
            assert!(diagnostics[0].message.contains("anonymous lifetime"));
            let sp = diagnostics[0].spans[0].span;
            assert_eq!(rs.get(sp.start..sp.end), Some("'_"));
        }
    }

    #[test]
    fn rejects_as_casts_in_expressions_while_preserving_use_alias() {
        let rs = "pub fn widen(b: u8) -> i32 { return b as i32; }\n";
        let res = Unlowerer::new().unlower(rs);
        assert!(res.is_err());
        if let Err(UnlowerError { diagnostics }) = res {
            assert_eq!(diagnostics[0].code.as_deref(), Some("VR3001"));
            assert!(diagnostics[0].message.contains("`as` casts"));
            let sp = diagnostics[0].spans[0].span;
            assert_eq!(rs.get(sp.start..sp.end), Some("as"));
        }

        let valid_use = "use std::collections::HashMap as Map;\n";
        assert!(Unlowerer::new().unlower(valid_use).is_ok());
    }
}
