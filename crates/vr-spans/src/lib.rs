#![forbid(unsafe_code)]

pub mod rustc_json;
pub mod rustc_map;
pub mod span_map;

pub use rustc_json::parse_rustc_json_diagnostics;
pub use rustc_map::{
    RustcChild, RustcDiagnostic, RustcExpansion, RustcSpan, map_rustc_diagnostic,
    map_rustc_diagnostic_for_file,
};
pub use span_map::{
    MappedSpan, SPAN_MAP_SCHEMA_VERSION, SegmentKind, SpanMap, SpanMapError, SpanMapHeader,
    SpanSegment, digest_bytes,
};

/// A half-open byte range `[start, end)` within a UTF-8 source buffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Span {
    pub start: usize,
    pub end: usize,
}

impl Span {
    #[must_use]
    pub const fn new(start: usize, end: usize) -> Self {
        if end < start {
            Self { start, end: start }
        } else {
            Self { start, end }
        }
    }

    #[must_use]
    pub const fn point(offset: usize) -> Self {
        Self {
            start: offset,
            end: offset,
        }
    }

    #[must_use]
    pub const fn len(self) -> usize {
        self.end.saturating_sub(self.start)
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }

    #[must_use]
    pub const fn clamp_to(self, max_len: usize) -> Self {
        let start = if self.start > max_len {
            max_len
        } else {
            self.start
        };
        let end = if self.end > max_len {
            max_len
        } else {
            self.end
        };
        Self::new(start, end)
    }

    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        let start = if self.start < other.start {
            self.start
        } else {
            other.start
        };
        let end = if self.end > other.end {
            self.end
        } else {
            other.end
        };
        Self::new(start, end)
    }
}

/// 1-based line number and 1-based Unicode scalar column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LineCol {
    pub line: usize,
    pub col: usize,
}

/// Fast byte-offset to 1-based `(line, unicode_scalar_col)` lookup table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineIndex {
    line_starts: Vec<usize>,
    source_len: usize,
}

impl LineIndex {
    #[must_use]
    pub fn new(source: &str) -> Self {
        let mut line_starts = vec![0];
        for (idx, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(idx + 1);
            }
        }
        Self {
            line_starts,
            source_len: source.len(),
        }
    }

    #[must_use]
    pub fn line_count(&self) -> usize {
        self.line_starts.len()
    }

    #[must_use]
    pub fn line_col(&self, source: &str, byte_offset: usize) -> LineCol {
        let clamped = byte_offset.min(self.source_len).min(source.len());
        let line_idx = match self.line_starts.binary_search(&clamped) {
            Ok(exact) => exact,
            Err(insert_pos) => insert_pos.saturating_sub(1),
        };
        let line_start = self.line_starts.get(line_idx).copied().unwrap_or(0);

        // Find the largest valid UTF-8 char boundary <= clamped.
        let mut safe_end = clamped;
        while safe_end > line_start && !source.is_char_boundary(safe_end) {
            safe_end = safe_end.saturating_sub(1);
        }

        let col_offset = source
            .get(line_start..safe_end)
            .map_or(0, |slice| slice.chars().count());

        LineCol {
            line: line_idx + 1,
            col: col_offset + 1,
        }
    }
}

/// An in-memory source file with precomputed line indexing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFile {
    pub path: String,
    pub source: String,
    line_index: LineIndex,
}

impl SourceFile {
    #[must_use]
    pub fn new(path: impl Into<String>, source: impl Into<String>) -> Self {
        let source = source.into();
        let line_index = LineIndex::new(&source);
        Self {
            path: path.into(),
            source,
            line_index,
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.source.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.source.is_empty()
    }

    #[must_use]
    pub fn line_col(&self, byte_offset: usize) -> LineCol {
        self.line_index.line_col(&self.source, byte_offset)
    }

    #[must_use]
    pub fn slice(&self, span: Span) -> Option<&str> {
        let clamped = span.clamp_to(self.source.len());
        self.source.get(clamped.start..clamped.end)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticLevel {
    Error,
    Warning,
    Note,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagnosticOrigin {
    Lexer,
    Parser,
    Lower,
    Unlower,
    Rustc,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagnosticSpan {
    pub span: Span,
    pub is_primary: bool,
    pub label: Option<String>,
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub origin: DiagnosticOrigin,
    pub level: DiagnosticLevel,
    pub code: Option<String>,
    pub message: String,
    pub spans: Vec<DiagnosticSpan>,
    pub notes: Vec<String>,
}

impl Diagnostic {
    #[must_use]
    pub fn error(origin: DiagnosticOrigin, message: impl Into<String>, span: Span) -> Self {
        Self {
            origin,
            level: DiagnosticLevel::Error,
            code: None,
            message: message.into(),
            spans: vec![DiagnosticSpan {
                span,
                is_primary: true,
                label: None,
                suggestion: None,
            }],
            notes: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_code(mut self, code: impl Into<String>) -> Self {
        self.code = Some(code.into());
        self
    }

    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_index_handles_ascii_unicode_and_eof() {
        // "\u{03B1}" is 2 UTF-8 bytes, 1 scalar. "\u{1F600}" is 4 UTF-8 bytes, 1 scalar.
        let src = "Dim \u{03B1} = 1\nDim \u{1F600} = 2";
        let file = SourceFile::new("test.vr", src);

        assert_eq!(file.line_col(0), LineCol { line: 1, col: 1 });
        // "Dim " is 4 bytes; after "\u{03B1}" is byte 6, col 6 (1-based: D,i,m,' ',alpha, next=' ')
        assert_eq!(file.line_col(4), LineCol { line: 1, col: 5 });
        assert_eq!(file.line_col(6), LineCol { line: 1, col: 6 });

        // Line 2 starts right after '\n' at byte 11
        let line2_start = "Dim \u{03B1} = 1\n".len();
        assert_eq!(file.line_col(line2_start), LineCol { line: 2, col: 1 });
        // After "Dim \u{1F600}" (4 + 4 bytes from line2_start), col should be 6
        assert_eq!(file.line_col(line2_start + 8), LineCol { line: 2, col: 6 });
        // EOF and beyond clamp cleanly
        let eof = file.line_col(src.len());
        assert_eq!(eof, LineCol { line: 2, col: 10 });
        assert_eq!(file.line_col(src.len() + 99), eof);
    }
}
