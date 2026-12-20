/// Focused correctness snippet for differential generated `.vr` vs native `.rs` reference testing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrectnessSnippet {
    pub id: &'static str,
    pub description: &'static str,
    pub jsx: bool,
    pub content: String,
}

/// Deterministic benchmark corpus case (family x size).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusCase {
    pub id: String,
    pub family: &'static str,
    pub size_label: &'static str,
    pub jsx: bool,
    pub target_bytes: usize,
    pub content: String,
}

pub const CORPUS_FAMILIES: &[&str] = &["js", "ts", "jsx", "unicode", "pathological"];
pub const CORPUS_SIZES: &[(&str, usize)] =
    &[("1KiB", 1024), ("100KiB", 102_400), ("1MiB", 1_048_576)];

/// Returns all 8 focused correctness snippets covering scanner edge cases.
#[must_use]
pub fn correctness_snippets() -> Vec<CorrectnessSnippet> {
    vec![
        CorrectnessSnippet {
            id: "comments",
            description: "Line and block comments including leading/trailing attachment",
            jsx: false,
            content: String::from(
                "// lead comment\nlet a = 1; /* block * comment */ let b = 2;\n/* multi\nline */ // tail\n",
            ),
        },
        CorrectnessSnippet {
            id: "unicode_idents",
            description: "Multibyte UTF-8 identifiers and strings",
            jsx: false,
            content: String::from(
                "const \u{03B1}\u{03B2} = \"caf\u{00E9}\";\nlet \u{6F22}\u{5B57} = \u{03B1}\u{03B2};\n",
            ),
        },
        CorrectnessSnippet {
            id: "escaped_strings",
            description: "Single and double quoted strings with backslash escapes",
            jsx: false,
            content: String::from(
                "const s1 = \"hello \\\"world\\\" \\n \\\\ path\";\nconst s2 = 'it\\'s ok';\n",
            ),
        },
        CorrectnessSnippet {
            id: "template_literals",
            description: "Template literals with escapes and interpolation markers",
            jsx: false,
            content: String::from("const msg = `hello ${name} and \\`escaped\\` line\nnext`;\n"),
        },
        CorrectnessSnippet {
            id: "regex_vs_division",
            description: "Regex literal after operator/keyword vs division after identifier/number",
            jsx: false,
            content: String::from(
                "const re = /[a-z]+\\/foo/gi;\nconst ratio = total / count / 2;\nreturn /bar\\d+/m;\n",
            ),
        },
        CorrectnessSnippet {
            id: "jsx_basics",
            description: "JSX opening/closing/self-closing tags and text segments",
            jsx: true,
            content: String::from(
                "const el = <Card title=\"demo\"><span className=\"ok\">hello</span><br /></Card>;\n",
            ),
        },
        CorrectnessSnippet {
            id: "malformed_tokens",
            description: "Unterminated string, unterminated comment, and unexpected characters",
            jsx: false,
            content: String::from(
                "let bad1 = \"unterminated\nlet bad2 = @ # ;\n/* unterminated block",
            ),
        },
        CorrectnessSnippet {
            id: "eof_handling",
            description: "Whitespace and trailing comment without newline before EOF",
            jsx: false,
            content: String::from("   \t\n// trailing comment without newline"),
        },
    ]
}

/// Generates all 15 deterministic corpus cases (5 families x 3 exact byte sizes).
#[must_use]
pub fn generate_corpus_cases() -> Vec<CorpusCase> {
    let mut cases = Vec::with_capacity(CORPUS_FAMILIES.len() * CORPUS_SIZES.len());
    for &family in CORPUS_FAMILIES {
        let jsx = family == "jsx";
        for &(size_label, target_bytes) in CORPUS_SIZES {
            let content = build_family_buffer(family, target_bytes);
            cases.push(CorpusCase {
                id: format!("{family}_{size_label}"),
                family,
                size_label,
                jsx,
                target_bytes,
                content,
            });
        }
    }
    cases
}

fn build_family_buffer(family: &str, target_bytes: usize) -> String {
    let seed: &str = match family {
        "js" => {
            "// js chunk\n\
             function compute(a, b) {\n\
               const sum = a + b * 42 / 3;\n\
               const re = /^[a-z0-9_]+\\/v1/i;\n\
               const msg = \"esc \\\"ok\\\"\" + 'single';\n\
               return sum > 10 ? re : msg;\n\
             }\n"
        }
        "ts" => {
            "/* ts interface & generics */\n\
             export interface Box<T> { value: T; label: string; }\n\
             export function wrap<T>(v: T, k: number): Box<T> {\n\
               const tag = `item_${k}`;\n\
               return { value: v, label: tag };\n\
             }\n"
        }
        "jsx" => {
            "export function Panel(props) {\n\
               return <section className=\"panel\"><h1>{props.title}</h1><p>Body text</p><hr /></section>;\n\
             }\n"
        }
        "unicode" => {
            "// \u{6F22}\u{5B57} comment\n\
             const \u{03B1}\u{03B2}_1 = \"caf\u{00E9} \u{6F22}\u{5B57} \u{1F600}\";\n\
             let \u{03B3} = `\u{03C0}=${314}`;\n"
        }
        "pathological" => {
            "/* *** / * / *** */\n\
             const r = /a\\/b\\/c[0-9]+/gim;\n\
             const d = x / y / z / 2;\n\
             const s = \"a\\\"b\\\\c\\\"d\";\n\
             const t = `x\\`y\\${z}`;\n\
             let bad = \"unterm\n"
        }
        _ => "let x = 1;\n",
    };

    let mut out = String::with_capacity(target_bytes);
    while out.len() + seed.len() <= target_bytes {
        out.push_str(seed);
    }

    if out.len() < target_bytes {
        let rem = target_bytes - out.len();
        let mut take = rem.min(seed.len());
        while take > 0 && !seed.is_char_boundary(take) {
            take -= 1;
        }
        if let Some(prefix) = seed.get(..take) {
            out.push_str(prefix);
        }
        while out.len() < target_bytes {
            out.push(' ');
        }
    }

    out
}
