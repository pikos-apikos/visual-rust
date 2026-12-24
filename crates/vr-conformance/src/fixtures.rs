use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::oracle::{
    VERDICT_NEGATIVE_COMPILE_PASS, VERDICT_NEGATIVE_UNLOWER_PASS, VERDICT_POSITIVE_PASS,
};

/// Parsed expectations and loaded sources for a single conformance fixture on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FixtureKind {
    Positive {
        vr_source: String,
        rs_source: String,
        prefix_rs: Option<String>,
        suffix_rs: Option<String>,
        expected_verdict: String,
        expected_exit_code: i32,
    },
    NegativeCompile {
        vr_source: String,
        rs_source: String,
        expected_verdict: String,
        expected_code: String,
        allow_codeless_error: Option<String>,
        codeless_error_tag: Option<String>,
        error_class: String,
        expected_line: usize,
        expected_col: Option<usize>,
        expected_anchor: String,
        expect_macro_note: bool,
        expect_opaque_segment: bool,
        expect_suggestion_suppressed: bool,
    },
    NegativeUnlower {
        rs_source: String,
        expected_verdict: String,
        expected_code: String,
        expected_token: String,
        error_class: String,
    },
}

impl FixtureKind {
    #[must_use]
    pub const fn sort_rank(&self) -> u8 {
        match self {
            Self::Positive { .. } => 0,
            Self::NegativeCompile { .. } => 1,
            Self::NegativeUnlower { .. } => 2,
        }
    }
}

/// A single conformance fixture discovered from disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fixture {
    pub id: String,
    pub category: String,
    pub description: String,
    pub dir_name: String,
    pub kind: FixtureKind,
}

/// Returns the default on-disk fixtures directory (`crates/vr-conformance/fixtures`).
#[must_use]
pub fn default_fixtures_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures")
}

/// Auto-discovers, validates, and deterministically sorts all fixtures under `dir`.
///
/// Every subdirectory under `dir` is treated as a fixture directory containing `expected.json`,
/// `reference.rs`, and (for `positive` and `negative_compile` fixtures) `source.vr`.
/// Regular files at the top level (such as `README.md`) are ignored.
///
/// # Errors
/// Returns a structured error string if `dir` cannot be read, any fixture is missing required
/// files, `negative_unlower` unexpectedly contains `source.vr`, `expected.json` is invalid, or
/// duplicate fixture IDs are present.
fn read_bounded_regular_file(path: &Path, max_bytes: u64) -> Result<String, String> {
    use std::io::Read;
    let meta = fs::symlink_metadata(path).map_err(|e| format!("{e}"))?;
    if !meta.file_type().is_file() {
        return Err(String::from("not a regular file"));
    }
    if meta.len() > max_bytes {
        return Err(format!("file exceeds maximum size ({max_bytes} bytes)"));
    }
    let file = fs::File::open(path).map_err(|e| format!("{e}"))?;
    let mut buf = Vec::new();
    file.take(max_bytes + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("{e}"))?;
    if (buf.len() as u64) > max_bytes {
        return Err(format!("file exceeds maximum size ({max_bytes} bytes)"));
    }
    String::from_utf8(buf).map_err(|_| String::from("file is not valid UTF-8"))
}

const MAX_FIXTURE_FILE_BYTES: u64 = 16 * 1024 * 1024;

pub fn load_fixtures_from_dir(dir: &Path) -> Result<Vec<Fixture>, String> {
    let entries = fs::read_dir(dir)
        .map_err(|e| format!("failed to read fixtures directory `{}`: {e}", dir.display()))?;

    let mut subdirs: Vec<PathBuf> = Vec::new();
    for entry_res in entries {
        let entry = entry_res.map_err(|e| format!("failed to read directory entry: {e}"))?;
        let ftype = entry
            .file_type()
            .map_err(|e| format!("failed to inspect directory entry type: {e}"))?;
        if ftype.is_dir() {
            subdirs.push(entry.path());
        }
    }
    subdirs.sort();

    let mut fixtures = Vec::with_capacity(subdirs.len());
    let mut seen_ids: BTreeSet<String> = BTreeSet::new();

    for subdir in subdirs {
        let fixture = load_single_fixture(&subdir)?;
        if !seen_ids.insert(fixture.id.clone()) {
            return Err(format!(
                "duplicate fixture id `{}` in `{}`",
                fixture.id, fixture.dir_name
            ));
        }
        fixtures.push(fixture);
    }

    if fixtures.is_empty() {
        return Err(format!(
            "no fixture directories discovered under `{}`",
            dir.display()
        ));
    }

    fixtures.sort_by(|a, b| {
        a.kind
            .sort_rank()
            .cmp(&b.kind.sort_rank())
            .then_with(|| natural_id_cmp(&a.id, &b.id))
            .then_with(|| a.dir_name.cmp(&b.dir_name))
    });

    Ok(fixtures)
}

fn load_single_fixture(dir: &Path) -> Result<Fixture, String> {
    let dir_name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("<unknown>")
        .to_string();

    let expected_path = dir.join("expected.json");
    let expected_raw = read_bounded_regular_file(&expected_path, MAX_FIXTURE_FILE_BYTES)
        .map_err(|e| format!("fixture `{dir_name}` missing or unreadable expected.json: {e}"))?;
    if !expected_raw.is_ascii() {
        return Err(format!(
            "fixture `{dir_name}` expected.json must be pure ASCII"
        ));
    }

    let root = parse_json(&expected_raw)
        .map_err(|e| format!("fixture `{dir_name}` invalid expected.json: {e}"))?;
    let obj = root
        .as_object()
        .ok_or_else(|| format!("fixture `{dir_name}` expected.json root must be a JSON object"))?;

    let id = req_nonempty_str(obj, "id", &dir_name)?;
    let category = req_nonempty_str(obj, "category", &dir_name)?;
    let description = req_str(obj, "description", &dir_name)?;
    let kind_str = req_nonempty_str(obj, "kind", &dir_name)?;

    let rs_path = dir.join("reference.rs");
    let rs_source = read_bounded_regular_file(&rs_path, MAX_FIXTURE_FILE_BYTES)
        .map_err(|e| format!("fixture `{dir_name}` missing or unreadable reference.rs: {e}"))?;
    let vr_path = dir.join("source.vr");
    let prefix_path = dir.join("prefix.rs");
    let suffix_path = dir.join("suffix.rs");

    let kind = match kind_str.as_str() {
        "positive" => {
            let vr_source =
                read_bounded_regular_file(&vr_path, MAX_FIXTURE_FILE_BYTES).map_err(|e| {
                    format!("fixture `{dir_name}` missing or unreadable source.vr: {e}")
                })?;
            let prefix_rs = read_optional_ascii_fragment(&prefix_path, "prefix.rs", &dir_name)?;
            let suffix_rs = read_optional_ascii_fragment(&suffix_path, "suffix.rs", &dir_name)?;
            let expected_verdict = req_verdict(obj, VERDICT_POSITIVE_PASS, "positive", &dir_name)?;
            let expected_exit_code = req_i32(obj, "expected_exit_code", &dir_name)?;
            FixtureKind::Positive {
                vr_source,
                rs_source,
                prefix_rs,
                suffix_rs,
                expected_verdict,
                expected_exit_code,
            }
        }
        "negative_compile" => {
            if prefix_path.exists() || suffix_path.exists() {
                return Err(format!(
                    "fixture `{dir_name}` has kind `negative_compile` and must not contain prefix.rs or suffix.rs"
                ));
            }
            let vr_source =
                read_bounded_regular_file(&vr_path, MAX_FIXTURE_FILE_BYTES).map_err(|e| {
                    format!("fixture `{dir_name}` missing or unreadable source.vr: {e}")
                })?;
            let expected_verdict = req_verdict(
                obj,
                VERDICT_NEGATIVE_COMPILE_PASS,
                "negative_compile",
                &dir_name,
            )?;
            let expected_code = req_nonempty_str(obj, "expected_code", &dir_name)?;
            let allow_codeless_error = opt_str(obj, "allow_codeless_error", &dir_name)?;
            let codeless_error_tag = opt_str(obj, "codeless_error_tag", &dir_name)?;
            let error_class = req_nonempty_str(obj, "error_class", &dir_name)?;
            let expected_line = req_usize(obj, "expected_line", &dir_name)?;
            let expected_col = opt_usize(obj, "expected_col", &dir_name)?;
            let expected_anchor = req_nonempty_str(obj, "expected_anchor", &dir_name)?;
            let expect_macro_note = req_bool(obj, "expect_macro_note", &dir_name)?;
            let expect_opaque_segment = req_bool(obj, "expect_opaque_segment", &dir_name)?;
            let expect_suggestion_suppressed =
                req_bool(obj, "expect_suggestion_suppressed", &dir_name)?;
            FixtureKind::NegativeCompile {
                vr_source,
                rs_source,
                expected_verdict,
                expected_code,
                allow_codeless_error,
                codeless_error_tag,
                error_class,
                expected_line,
                expected_col,
                expected_anchor,
                expect_macro_note,
                expect_opaque_segment,
                expect_suggestion_suppressed,
            }
        }
        "negative_unlower" => {
            if vr_path.exists() {
                return Err(format!(
                    "fixture `{dir_name}` has kind `negative_unlower` and must not contain source.vr"
                ));
            }
            if prefix_path.exists() || suffix_path.exists() {
                return Err(format!(
                    "fixture `{dir_name}` has kind `negative_unlower` and must not contain prefix.rs or suffix.rs"
                ));
            }
            let expected_verdict = req_verdict(
                obj,
                VERDICT_NEGATIVE_UNLOWER_PASS,
                "negative_unlower",
                &dir_name,
            )?;
            let expected_code = req_nonempty_str(obj, "expected_code", &dir_name)?;
            let expected_token = req_nonempty_str(obj, "expected_token", &dir_name)?;
            let error_class = req_nonempty_str(obj, "error_class", &dir_name)?;
            FixtureKind::NegativeUnlower {
                rs_source,
                expected_verdict,
                expected_code,
                expected_token,
                error_class,
            }
        }
        other => {
            return Err(format!(
                "fixture `{dir_name}` unknown kind `{other}` (expected positive, negative_compile, or negative_unlower)"
            ));
        }
    };

    Ok(Fixture {
        id,
        category,
        description,
        dir_name,
        kind,
    })
}

fn read_optional_ascii_fragment(
    path: &Path,
    name: &str,
    dir_name: &str,
) -> Result<Option<String>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let content = read_bounded_regular_file(path, MAX_FIXTURE_FILE_BYTES)
        .map_err(|e| format!("fixture `{dir_name}` unreadable {name}: {e}"))?;
    if !content.is_ascii() {
        return Err(format!("fixture `{dir_name}` {name} must be pure ASCII"));
    }
    Ok(Some(content))
}

fn split_natural_id(s: &str) -> (&str, Option<u64>) {
    let idx = s.find(|c: char| c.is_ascii_digit()).unwrap_or(s.len());
    let prefix = s.get(..idx).unwrap_or(s);
    let num = s.get(idx..).and_then(|rest| rest.parse::<u64>().ok());
    (prefix, num)
}

fn natural_id_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let (pa, na) = split_natural_id(a);
    let (pb, nb) = split_natural_id(b);
    pa.cmp(pb).then_with(|| na.cmp(&nb)).then_with(|| a.cmp(b))
}

fn req_str(obj: &BTreeMap<String, JsonValue>, key: &str, ctx: &str) -> Result<String, String> {
    match obj.get(key) {
        Some(JsonValue::Str(s)) => Ok(s.clone()),
        _ => Err(format!("fixture `{ctx}` expected string field `{key}`")),
    }
}

fn req_nonempty_str(
    obj: &BTreeMap<String, JsonValue>,
    key: &str,
    ctx: &str,
) -> Result<String, String> {
    let val = req_str(obj, key, ctx)?;
    if val.trim().is_empty() {
        return Err(format!("fixture `{ctx}` field `{key}` must not be empty"));
    }
    Ok(val)
}

fn req_verdict(
    obj: &BTreeMap<String, JsonValue>,
    canonical: &str,
    kind: &str,
    ctx: &str,
) -> Result<String, String> {
    let verdict = req_nonempty_str(obj, "expected_verdict", ctx)?;
    if verdict != canonical {
        return Err(format!(
            "fixture `{ctx}` invalid expected_verdict `{verdict}` for kind `{kind}` (expected `{canonical}`)"
        ));
    }
    Ok(verdict)
}

fn opt_str(
    obj: &BTreeMap<String, JsonValue>,
    key: &str,
    ctx: &str,
) -> Result<Option<String>, String> {
    match obj.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Str(s)) => Ok(Some(s.clone())),
        _ => Err(format!(
            "fixture `{ctx}` expected string or null field `{key}`"
        )),
    }
}

fn req_bool(obj: &BTreeMap<String, JsonValue>, key: &str, ctx: &str) -> Result<bool, String> {
    match obj.get(key) {
        Some(JsonValue::Bool(b)) => Ok(*b),
        _ => Err(format!("fixture `{ctx}` expected boolean field `{key}`")),
    }
}

fn req_i32(obj: &BTreeMap<String, JsonValue>, key: &str, ctx: &str) -> Result<i32, String> {
    match obj.get(key) {
        Some(JsonValue::Int(n)) => {
            i32::try_from(*n).map_err(|_| format!("fixture `{ctx}` field `{key}` out of i32 range"))
        }
        _ => Err(format!("fixture `{ctx}` expected integer field `{key}`")),
    }
}

fn req_usize(obj: &BTreeMap<String, JsonValue>, key: &str, ctx: &str) -> Result<usize, String> {
    match obj.get(key) {
        Some(JsonValue::Int(n)) => usize::try_from(*n)
            .map_err(|_| format!("fixture `{ctx}` field `{key}` must be non-negative integer")),
        _ => Err(format!("fixture `{ctx}` expected integer field `{key}`")),
    }
}

fn opt_usize(
    obj: &BTreeMap<String, JsonValue>,
    key: &str,
    ctx: &str,
) -> Result<Option<usize>, String> {
    match obj.get(key) {
        None | Some(JsonValue::Null) => Ok(None),
        Some(JsonValue::Int(n)) => usize::try_from(*n)
            .map(Some)
            .map_err(|_| format!("fixture `{ctx}` field `{key}` must be non-negative integer")),
        _ => Err(format!(
            "fixture `{ctx}` expected integer or null field `{key}`"
        )),
    }
}

// =============================================================================
// Minimal std-only RFC 8259 JSON parser (panic-free, depth-bounded)
// =============================================================================

const MAX_JSON_DEPTH: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq)]
enum JsonValue {
    Null,
    Bool(bool),
    Int(i64),
    Str(String),
    Array(Vec<JsonValue>),
    Object(BTreeMap<String, JsonValue>),
}

impl JsonValue {
    fn as_object(&self) -> Option<&BTreeMap<String, JsonValue>> {
        match self {
            Self::Object(map) => Some(map),
            _ => None,
        }
    }
}

struct JsonParser<'a> {
    src: &'a str,
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

fn parse_json(input: &str) -> Result<JsonValue, String> {
    let mut parser = JsonParser {
        src: input,
        bytes: input.as_bytes(),
        pos: 0,
        depth: 0,
    };
    parser.skip_ws();
    let val = parser.parse_value()?;
    parser.skip_ws();
    if parser.pos != parser.bytes.len() {
        return Err(format!("trailing bytes at offset {}", parser.pos));
    }
    Ok(val)
}

impl JsonParser<'_> {
    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\n' | b'\r') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Result<JsonValue, String> {
        if self.depth >= MAX_JSON_DEPTH {
            return Err(String::from("JSON nesting depth exceeded"));
        }
        self.skip_ws();
        match self.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string().map(JsonValue::Str),
            Some(b't') => self.expect_literal("true").map(|()| JsonValue::Bool(true)),
            Some(b'f') => self
                .expect_literal("false")
                .map(|()| JsonValue::Bool(false)),
            Some(b'n') => self.expect_literal("null").map(|()| JsonValue::Null),
            Some(b'-' | b'0'..=b'9') => self.parse_int().map(JsonValue::Int),
            Some(b) => Err(format!("unexpected byte 0x{b:02x} at offset {}", self.pos)),
            None => Err(String::from("unexpected end of JSON input")),
        }
    }

    fn expect_literal(&mut self, lit: &str) -> Result<(), String> {
        if self
            .src
            .get(self.pos..)
            .is_some_and(|rest| rest.starts_with(lit))
        {
            self.pos += lit.len();
            Ok(())
        } else {
            Err(format!("expected `{lit}` at offset {}", self.pos))
        }
    }

    fn parse_object(&mut self) -> Result<JsonValue, String> {
        self.pos += 1; // '{'
        self.depth += 1;
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonValue::Object(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                return Err(format!("expected string key at offset {}", self.pos));
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                return Err(format!("expected `:` at offset {}", self.pos));
            }
            self.pos += 1;
            let val = self.parse_value()?;
            map.insert(key, val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b'}') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonValue::Object(map));
                }
                _ => {
                    return Err(format!("expected `,` or `}}` at offset {}", self.pos));
                }
            }
        }
    }

    fn parse_array(&mut self) -> Result<JsonValue, String> {
        self.pos += 1; // '['
        self.depth += 1;
        let mut items = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Ok(JsonValue::Array(items));
        }
        loop {
            let val = self.parse_value()?;
            items.push(val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Ok(JsonValue::Array(items));
                }
                _ => {
                    return Err(format!("expected `,` or `]` at offset {}", self.pos));
                }
            }
        }
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.pos += 1; // '"'
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            if b == b'"' {
                self.pos += 1;
                return Ok(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let Some(&esc) = self.bytes.get(self.pos) else {
                    return Err(String::from("unterminated escape sequence"));
                };
                self.pos += 1;
                match esc {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'b' => out.push('\u{0008}'),
                    b'f' => out.push('\u{000C}'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'u' => {
                        let code = self.parse_hex4()?;
                        if (0xD800..=0xDBFF).contains(&code) {
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return Err(String::from("unpaired high UTF-16 surrogate"));
                            }
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return Err(String::from("invalid low UTF-16 surrogate"));
                            }
                            let combined = 0x10000
                                + (((u32::from(code) - 0xD800) << 10) | (u32::from(low) - 0xDC00));
                            let ch = char::from_u32(combined)
                                .ok_or_else(|| String::from("invalid Unicode scalar"))?;
                            out.push(ch);
                        } else {
                            let ch = char::from_u32(u32::from(code))
                                .ok_or_else(|| String::from("invalid Unicode escape"))?;
                            out.push(ch);
                        }
                    }
                    other => {
                        return Err(format!("invalid escape `\\{}`", other as char));
                    }
                }
            } else if b < 0x20 {
                return Err(format!("unescaped control byte at offset {}", self.pos));
            } else if b < 0x80 {
                out.push(b as char);
                self.pos += 1;
            } else {
                let ch = self
                    .src
                    .get(self.pos..)
                    .and_then(|s| s.chars().next())
                    .ok_or_else(|| String::from("invalid UTF-8 in JSON string"))?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        Err(String::from("unterminated JSON string"))
    }

    fn parse_hex4(&mut self) -> Result<u16, String> {
        let slice = self
            .src
            .get(self.pos..self.pos + 4)
            .ok_or_else(|| String::from("truncated \\uXXXX escape"))?;
        self.pos += 4;
        u16::from_str_radix(slice, 16).map_err(|_| format!("invalid hex escape `\\u{slice}`"))
    }

    fn parse_int(&mut self) -> Result<i64, String> {
        let start = self.pos;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        let digit_start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == digit_start {
            return Err(format!("invalid integer at offset {start}"));
        }
        let slice = self
            .src
            .get(start..self.pos)
            .ok_or_else(|| String::from("invalid integer slice"))?;
        slice
            .parse::<i64>()
            .map_err(|_| format!("integer out of range `{slice}`"))
    }
}
