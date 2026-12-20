use std::collections::BTreeMap;

use crate::{DiagnosticLevel, RustcChild, RustcDiagnostic, RustcExpansion, RustcSpan};

const MAX_JSON_DEPTH: usize = 128;

#[derive(Debug, Clone, PartialEq)]
enum JsonValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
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

    fn as_array(&self) -> Option<&[JsonValue]> {
        match self {
            Self::Array(arr) => Some(arr),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            _ => None,
        }
    }

    fn as_usize(&self) -> Option<usize> {
        match self {
            Self::Int(n) if *n >= 0 => usize::try_from(*n).ok(),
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

impl<'a> JsonParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            src: input,
            bytes: input.as_bytes(),
            pos: 0,
            depth: 0,
        }
    }

    fn parse(mut self) -> Option<JsonValue> {
        self.skip_ws();
        let val = self.parse_value()?;
        self.skip_ws();
        if self.pos == self.bytes.len() {
            Some(val)
        } else {
            None
        }
    }

    fn skip_ws(&mut self) {
        while let Some(&b) = self.bytes.get(self.pos) {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self) -> Option<JsonValue> {
        if self.depth >= MAX_JSON_DEPTH {
            return None;
        }
        self.skip_ws();
        match self.peek()? {
            b'{' => self.parse_object(),
            b'[' => self.parse_array(),
            b'"' => self.parse_string().map(JsonValue::Str),
            b't' => self.consume_literal(b"true", JsonValue::Bool(true)),
            b'f' => self.consume_literal(b"false", JsonValue::Bool(false)),
            b'n' => self.consume_literal(b"null", JsonValue::Null),
            b'-' | b'0'..=b'9' => self.parse_number(),
            _ => None,
        }
    }

    fn consume_literal(&mut self, lit: &[u8], val: JsonValue) -> Option<JsonValue> {
        if self.bytes.get(self.pos..self.pos + lit.len()) == Some(lit) {
            self.pos += lit.len();
            Some(val)
        } else {
            None
        }
    }

    fn parse_object(&mut self) -> Option<JsonValue> {
        self.depth += 1;
        self.pos += 1; // '{'
        let mut map = BTreeMap::new();
        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
            self.depth -= 1;
            return Some(JsonValue::Object(map));
        }
        loop {
            self.skip_ws();
            if self.peek() != Some(b'"') {
                self.depth -= 1;
                return None;
            }
            let key = self.parse_string()?;
            self.skip_ws();
            if self.peek() != Some(b':') {
                self.depth -= 1;
                return None;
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
                    return Some(JsonValue::Object(map));
                }
                _ => {
                    self.depth -= 1;
                    return None;
                }
            }
        }
    }

    fn parse_array(&mut self) -> Option<JsonValue> {
        self.depth += 1;
        self.pos += 1; // '['
        let mut arr = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            self.depth -= 1;
            return Some(JsonValue::Array(arr));
        }
        loop {
            let val = self.parse_value()?;
            arr.push(val);
            self.skip_ws();
            match self.peek() {
                Some(b',') => {
                    self.pos += 1;
                }
                Some(b']') => {
                    self.pos += 1;
                    self.depth -= 1;
                    return Some(JsonValue::Array(arr));
                }
                _ => {
                    self.depth -= 1;
                    return None;
                }
            }
        }
    }

    fn parse_string(&mut self) -> Option<String> {
        if self.peek() != Some(b'"') {
            return None;
        }
        self.pos += 1;
        let mut out = String::new();
        while let Some(&b) = self.bytes.get(self.pos) {
            if b == b'"' {
                self.pos += 1;
                return Some(out);
            }
            if b == b'\\' {
                self.pos += 1;
                let esc = *self.bytes.get(self.pos)?;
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
                            // High surrogate must be followed by \uXXXX low surrogate.
                            if self.bytes.get(self.pos..self.pos + 2) != Some(b"\\u") {
                                return None;
                            }
                            self.pos += 2;
                            let low = self.parse_hex4()?;
                            if !(0xDC00..=0xDFFF).contains(&low) {
                                return None;
                            }
                            let combined = 0x10000
                                + ((u32::from(code) - 0xD800) << 10)
                                + (u32::from(low) - 0xDC00);
                            out.push(char::from_u32(combined)?);
                        } else {
                            out.push(char::from_u32(u32::from(code))?);
                        }
                    }
                    _ => return None,
                }
            } else if b < 0x20 {
                return None;
            } else if b < 0x80 {
                out.push(char::from(b));
                self.pos += 1;
            } else {
                // O(1) slice into validated UTF-8 input for multi-byte scalar.
                let ch = self.src.get(self.pos..)?.chars().next()?;
                out.push(ch);
                self.pos += ch.len_utf8();
            }
        }
        None
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        let hex_bytes = self.bytes.get(self.pos..self.pos + 4)?;
        let hex_str = std::str::from_utf8(hex_bytes).ok()?;
        let val = u16::from_str_radix(hex_str, 16).ok()?;
        self.pos += 4;
        Some(val)
    }

    fn parse_number(&mut self) -> Option<JsonValue> {
        let start = self.pos;
        let mut is_float = false;
        if self.peek() == Some(b'-') {
            self.pos += 1;
        }
        match self.peek()? {
            b'0' => self.pos += 1,
            b'1'..=b'9' => {
                while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                    self.pos += 1;
                }
            }
            _ => return None,
        }
        if self.peek() == Some(b'.') {
            is_float = true;
            self.pos += 1;
            if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
                return None;
            }
            while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            is_float = true;
            self.pos += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.pos += 1;
            }
            if !self.peek().is_some_and(|b| b.is_ascii_digit()) {
                return None;
            }
            while self.peek().is_some_and(|b| b.is_ascii_digit()) {
                self.pos += 1;
            }
        }
        let slice = std::str::from_utf8(self.bytes.get(start..self.pos)?).ok()?;
        if is_float {
            slice.parse::<f64>().ok().map(JsonValue::Float)
        } else {
            slice.parse::<i64>().ok().map(JsonValue::Int)
        }
    }
}

/// Parses `rustc --error-format=json` stderr output lines into structured `RustcDiagnostic`s.
///
/// Non-diagnostic JSON lines (such as artifact notifications) and malformed lines are skipped
/// cleanly without panicking.
#[must_use]
pub fn parse_rustc_json_diagnostics(stderr: &str) -> Vec<RustcDiagnostic> {
    let mut out = Vec::new();
    for line in stderr.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('{') {
            continue;
        }
        let Some(val) = JsonParser::new(trimmed).parse() else {
            continue;
        };
        let Some(obj) = val.as_object() else {
            continue;
        };
        // Filter strictly for `"$message_type": "diagnostic"` when present.
        if let Some(mt) = obj.get("$message_type").and_then(JsonValue::as_str)
            && mt != "diagnostic"
        {
            continue;
        }
        if let Some(diag) = extract_diagnostic(obj) {
            // Skip rustc's synthetic summary line (`aborting due to N previous error(s)`).
            if diag.spans.is_empty() && diag.message.starts_with("aborting due to ") {
                continue;
            }
            out.push(diag);
        }
    }
    out
}

fn extract_diagnostic(obj: &BTreeMap<String, JsonValue>) -> Option<RustcDiagnostic> {
    let level_str = obj.get("level")?.as_str()?;
    let level = match level_str {
        "error" => DiagnosticLevel::Error,
        "warning" => DiagnosticLevel::Warning,
        "note" | "failure-note" => DiagnosticLevel::Note,
        "help" => DiagnosticLevel::Help,
        _ => return None,
    };
    let message = obj.get("message")?.as_str()?.to_owned();
    let code = obj
        .get("code")
        .and_then(JsonValue::as_object)
        .and_then(|c| c.get("code"))
        .and_then(JsonValue::as_str)
        .map(str::to_owned);

    let mut spans = Vec::new();
    if let Some(raw_spans) = obj.get("spans").and_then(JsonValue::as_array) {
        for sp in raw_spans {
            if let Some(parsed) = sp.as_object().and_then(extract_span) {
                spans.push(parsed);
            }
        }
    }

    let mut children = Vec::new();
    if let Some(raw_children) = obj.get("children").and_then(JsonValue::as_array) {
        for child in raw_children {
            if let Some(cobj) = child.as_object()
                && let Some(cmsg) = cobj.get("message").and_then(JsonValue::as_str)
            {
                let clevel = match cobj
                    .get("level")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("note")
                {
                    "help" => DiagnosticLevel::Help,
                    "warning" => DiagnosticLevel::Warning,
                    "error" => DiagnosticLevel::Error,
                    _ => DiagnosticLevel::Note,
                };
                let mut cspans = Vec::new();
                if let Some(raw_cspans) = cobj.get("spans").and_then(JsonValue::as_array) {
                    for sp in raw_cspans {
                        if let Some(parsed) = sp.as_object().and_then(extract_span) {
                            cspans.push(parsed);
                        }
                    }
                }
                children.push(RustcChild {
                    level: clevel,
                    message: cmsg.to_owned(),
                    spans: cspans,
                });
            }
        }
    }

    Some(RustcDiagnostic {
        level,
        code,
        message,
        spans,
        children,
    })
}

fn extract_span(obj: &BTreeMap<String, JsonValue>) -> Option<RustcSpan> {
    let file_name = obj
        .get("file_name")
        .and_then(JsonValue::as_str)
        .map(str::to_owned);
    let byte_start = obj.get("byte_start")?.as_usize()?;
    let byte_end = obj.get("byte_end")?.as_usize()?;
    let is_primary = obj
        .get("is_primary")
        .and_then(JsonValue::as_bool)
        .unwrap_or(false);
    let label = obj
        .get("label")
        .and_then(JsonValue::as_str)
        .map(str::to_owned);
    let suggested_replacement = obj
        .get("suggested_replacement")
        .and_then(JsonValue::as_str)
        .map(str::to_owned);
    let expansion = obj
        .get("expansion")
        .and_then(JsonValue::as_object)
        .and_then(|exp| {
            let macro_name = exp
                .get("macro_decl_name")
                .and_then(JsonValue::as_str)
                .unwrap_or("macro!")
                .to_owned();
            let call_site = exp
                .get("span")
                .and_then(JsonValue::as_object)
                .and_then(extract_span)?;
            Some(Box::new(RustcExpansion {
                macro_name,
                call_site: Box::new(call_site),
            }))
        });

    Some(RustcSpan {
        file_name,
        byte_start,
        byte_end,
        is_primary,
        label,
        suggested_replacement,
        expansion,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rustc_diagnostic_json_with_spans_expansion_and_children() {
        let stderr = r#"{"$message_type":"artifact","artifact":"libfoo.rmeta"}
{"$message_type":"diagnostic","message":"cannot borrow `x` as mutable","code":{"code":"E0596"},"level":"error","spans":[{"byte_start":12,"byte_end":18,"is_primary":true,"label":"cannot borrow as mutable","suggested_replacement":null,"expansion":{"macro_decl_name":"my_mac!","span":{"byte_start":4,"byte_end":20,"is_primary":true,"label":null,"suggested_replacement":null,"expansion":null}}}],"children":[{"level":"help","message":"consider changing this to be mutable"}]}
{"$message_type":"diagnostic","message":"aborting due to 1 previous error","code":null,"level":"error","spans":[],"children":[]}
"#;

        let diags = parse_rustc_json_diagnostics(stderr);
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].level, DiagnosticLevel::Error);
        assert_eq!(diags[0].code.as_deref(), Some("E0596"));
        assert_eq!(diags[0].spans.len(), 1);
        assert_eq!(diags[0].spans[0].byte_start, 12);
        assert_eq!(diags[0].spans[0].byte_end, 18);
        assert!(diags[0].spans[0].expansion.is_some());
        assert_eq!(diags[0].children.len(), 1);
        assert_eq!(diags[0].children[0].level, DiagnosticLevel::Help);
        assert_eq!(
            diags[0].children[0].message,
            "consider changing this to be mutable"
        );
    }

    #[test]
    fn rejects_excessively_deep_json_without_panicking() {
        let mut deep = String::new();
        for _ in 0..200 {
            deep.push('[');
        }
        for _ in 0..200 {
            deep.push(']');
        }
        assert!(JsonParser::new(&deep).parse().is_none());
    }

    #[test]
    fn decodes_json_unicode_surrogates_and_escapes() {
        let input = r#""line1\n\u03B1\uD83D\uDE00""#;
        let parsed = JsonParser::new(input).parse();
        assert_eq!(
            parsed,
            Some(JsonValue::Str(String::from("line1\n\u{03B1}\u{1F600}")))
        );
    }
}
