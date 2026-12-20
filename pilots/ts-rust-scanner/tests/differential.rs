#![forbid(unsafe_code)]

use std::fs;
use std::path::Path;

#[test]
fn authoritative_vr_modules_are_ascii_and_contain_zero_opaque_syntax() {
    let src_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let entries = fs::read_dir(&src_dir);
    assert!(entries.is_ok());
    let Ok(entries) = entries else {
        return;
    };

    let mut count = 0usize;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("vr") {
            count += 1;
            let text = fs::read_to_string(&path).unwrap_or_default();
            assert!(text.is_ascii(), "{} must be pure ASCII", path.display());
            assert!(
                !text.contains("#["),
                "{} must not contain opaque attributes",
                path.display()
            );
            assert!(
                !text.contains("#!["),
                "{} must not contain opaque inner attributes",
                path.display()
            );
            assert!(
                !text.contains("!("),
                "{} must not contain opaque macro calls",
                path.display()
            );
            assert!(
                !text.contains("!["),
                "{} must not contain opaque macro calls",
                path.display()
            );
            assert!(
                !text.contains("!{"),
                "{} must not contain opaque macro calls",
                path.display()
            );
        }
    }
    assert_eq!(count, 9, "expected 9 authoritative .vr scanner modules");
}

#[cfg(feature = "reference-baseline")]
mod differential {
    use ts_rust_scanner::generated;
    use ts_rust_scanner::reference;

    fn assert_scan_parity(src: &str, jsx: bool) {
        let g_var = if jsx {
            generated::token_kinds::LanguageVariant::Jsx
        } else {
            generated::token_kinds::LanguageVariant::Standard
        };
        let r_var = if jsx {
            reference::token_kinds::LanguageVariant::Jsx
        } else {
            reference::token_kinds::LanguageVariant::Standard
        };

        let g = generated::scanner_ls::scan_source(src, g_var);
        let r = reference::scanner_ls::scan_source(src, r_var);

        assert_eq!(g.token_count, r.token_count);
        assert_eq!(g.comment_count, r.comment_count);
        assert_eq!(g.fault_count, r.fault_count);
        assert_eq!(g.checksum, r.checksum);
        assert_eq!(g.tokens.len(), r.tokens.len());
        for (gt, rt) in g.tokens.iter().zip(r.tokens.iter()) {
            assert_eq!(gt.kind.code(), rt.kind.code());
            assert_eq!(gt.start, rt.start);
            assert_eq!(gt.stop, rt.stop);
            assert_eq!(gt.has_error, rt.has_error);
            assert_eq!(gt.unterminated, rt.unterminated);
        }

        assert_eq!(g.comments.len(), r.comments.len());
        for (gc, rc) in g.comments.iter().zip(r.comments.iter()) {
            assert_eq!(gc.kind.code(), rc.kind.code());
            assert_eq!(gc.attachment.code(), rc.attachment.code());
            assert_eq!(gc.start, rc.start);
            assert_eq!(gc.stop, rc.stop);
            assert_eq!(gc.unterminated, rc.unterminated);
        }

        assert_eq!(g.faults.len(), r.faults.len());
        for (gf, rf) in g.faults.iter().zip(r.faults.iter()) {
            assert_eq!(gf.kind.code(), rf.kind.code());
            assert_eq!(gf.start, rf.start);
            assert_eq!(gf.stop, rf.stop);
        }
    }

    fn assert_token_eq(
        gt: &generated::token_kinds::TokenRecord,
        rt: &reference::token_kinds::TokenRecord,
    ) {
        assert_eq!(gt.kind.code(), rt.kind.code());
        assert_eq!(gt.start, rt.start);
        assert_eq!(gt.stop, rt.stop);
        assert_eq!(gt.has_error, rt.has_error);
        assert_eq!(gt.unterminated, rt.unterminated);
    }

    fn assert_comment_eq(
        gc: &generated::token_kinds::CommentRange,
        rc: &reference::token_kinds::CommentRange,
    ) {
        assert_eq!(gc.kind.code(), rc.kind.code());
        assert_eq!(gc.attachment.code(), rc.attachment.code());
        assert_eq!(gc.start, rc.start);
        assert_eq!(gc.stop, rc.stop);
        assert_eq!(gc.unterminated, rc.unterminated);
    }

    fn assert_fault_eq(
        gf: &generated::token_kinds::ScanFault,
        rf: &reference::token_kinds::ScanFault,
    ) {
        assert_eq!(gf.kind.code(), rf.kind.code());
        assert_eq!(gf.start, rf.start);
        assert_eq!(gf.stop, rf.stop);
    }

    fn assert_opt_fault_eq(
        gf: &Option<generated::token_kinds::ScanFault>,
        rf: &Option<reference::token_kinds::ScanFault>,
    ) {
        assert_eq!(gf.is_some(), rf.is_some());
        if let (Some(g), Some(r)) = (gf, rf) {
            assert_fault_eq(g, r);
        }
    }

    #[test]
    fn generated_and_reference_produce_identical_tokens_comments_and_faults() {
        let cases: &[(&str, bool)] = &[
            (
                "// lead\nlet a = 1; /* block */ // trail\n/* unterminated",
                false,
            ),
            (
                "const \u{03B1}\u{03B2} = \"caf\u{00E9}\";\nlet \u{6F22}\u{5B57} = \u{03B1}\u{03B2};\n",
                false,
            ),
            (
                "const s1 = \"hello \\\"world\\\" \\\\ \";\nconst s2 = 'it\\'s ok';\n",
                false,
            ),
            (
                "const t = `hello ${name} \\`esc\\`\nnext`;\n",
                false,
            ),
            (
                "const re = /[a-z]+\\/foo/gi;\nconst ratio = total / count / 2;\nreturn /bar/m;\n",
                false,
            ),
            (
                "const el = <Card title=\"demo\"><span>hello</span><br /></Card>;\n",
                true,
            ),
            (
                "let bad1 = \"unterm\nlet bad2 = @ # ;\nconst u = `unterm",
                false,
            ),
            ("   \t\n// trailing comment without newline", false),
        ];

        for &(src, jsx) in cases {
            assert_scan_parity(src, jsx);
        }

        // Comment extraction element-by-element parity (leading, trailing, block, unterminated)
        let cmt_cases = [
            "// lead\nlet x = 1; /* trail */\n/* unclosed",
            "/* lead block */\nlet s = \"/* not a comment */\"; // trailing\n",
            "/* unterminated at eof",
        ];
        for cmt_src in cmt_cases {
            let (gc, gf) = generated::scanner_ls::extract_comment_ranges(cmt_src);
            let (rc, rf) = reference::scanner_ls::extract_comment_ranges(cmt_src);
            assert_eq!(gc.len(), rc.len());
            for (g, r) in gc.iter().zip(rc.iter()) {
                assert_comment_eq(g, r);
            }
            assert_eq!(gf.len(), rf.len());
            for (g, r) in gf.iter().zip(rf.iter()) {
                assert_fault_eq(g, r);
            }
        }

        // Rescan slash matrix: valid, invalid-start, out-of-bounds, unterminated newline, unterminated EOF
        let slash_cases: &[(&str, usize)] = &[
            ("/abc\\/def/gi", 0),
            ("x /foo/m", 2),
            ("not_a_slash", 0),
            ("/ok/", 99),
            ("/unterminated\nnext", 0),
            ("/unterminated_eof", 0),
        ];
        for &(src, start) in slash_cases {
            let (gt, gfault) = generated::scanner_ls::rescan_slash(src, start);
            let (rt, rfault) = reference::scanner_ls::rescan_slash(src, start);
            assert_token_eq(&gt, &rt);
            assert_opt_fault_eq(&gfault, &rfault);
        }

        // Rescan template continuation matrix: valid tail, valid middle, invalid-start, out-of-bounds, unterminated
        let tmpl_cases: &[(&str, usize)] = &[
            ("} mid ${x}`", 0),
            ("} tail`", 0),
            ("} esc \\` still `", 0),
            ("not_brace", 0),
            ("}`", 50),
            ("} unterminated template", 0),
        ];
        for &(src, start) in tmpl_cases {
            let (gt, gfault) = generated::scanner_ls::rescan_template(src, start);
            let (rt, rfault) = reference::scanner_ls::rescan_template(src, start);
            assert_token_eq(&gt, &rt);
            assert_opt_fault_eq(&gfault, &rfault);
        }

        // Rescan JSX text matrix across both Standard and Jsx variants
        let jsx_cases: &[(&str, usize, bool)] = &[
            ("hello world<span/>", 0, true),
            ("hello {expr}", 0, true),
            ("<immediate_tag/>", 0, true),
            ("plain text to eof", 0, true),
            ("out_of_bounds", 99, true),
            ("hello world<span/>", 0, false),
        ];
        for &(src, start, is_jsx) in jsx_cases {
            let g_var = if is_jsx {
                generated::token_kinds::LanguageVariant::Jsx
            } else {
                generated::token_kinds::LanguageVariant::Standard
            };
            let r_var = if is_jsx {
                reference::token_kinds::LanguageVariant::Jsx
            } else {
                reference::token_kinds::LanguageVariant::Standard
            };
            let gjsx = generated::scanner_ls::rescan_jsx(src, start, g_var);
            let rjsx = reference::scanner_ls::rescan_jsx(src, start, r_var);
            assert_eq!(gjsx.is_some(), rjsx.is_some());
            if let (Some(gj), Some(rj)) = (gjsx, rjsx) {
                assert_token_eq(&gj, &rj);
            }
        }

        // Util parity
        let chars: Vec<char> = "a\nb\nc".chars().collect();
        let gstarts = generated::scanner_util::compute_line_starts(&chars);
        let rstarts = reference::scanner_util::compute_line_starts(&chars);
        assert_eq!(gstarts, rstarts);
        assert_eq!(
            generated::scanner_util::line_col_at(&gstarts, 4),
            reference::scanner_util::line_col_at(&rstarts, 4)
        );
        assert_eq!(
            generated::scanner_util::fold_ascii_case("AbCd_123"),
            reference::scanner_util::fold_ascii_case("AbCd_123")
        );
    }
}
