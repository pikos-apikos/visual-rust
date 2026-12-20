use crate::{
    Diagnostic, DiagnosticLevel, DiagnosticOrigin, DiagnosticSpan, SegmentKind, Span, SpanMap,
};

/// Minimal representation of a `rustc --message-format=json` macro expansion frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustcExpansion {
    pub macro_name: String,
    pub call_site: Box<RustcSpan>,
}

/// Minimal representation of a `rustc --message-format=json` diagnostic span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustcSpan {
    pub byte_start: usize,
    pub byte_end: usize,
    pub is_primary: bool,
    pub label: Option<String>,
    pub suggested_replacement: Option<String>,
    pub expansion: Option<Box<RustcExpansion>>,
}

/// Minimal representation of a `rustc --message-format=json` diagnostic record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustcDiagnostic {
    pub level: DiagnosticLevel,
    pub code: Option<String>,
    pub message: String,
    pub spans: Vec<RustcSpan>,
}

/// Walks a `rustc` macro expansion chain to the outermost call-site span.
fn outermost_call_site(span: &RustcSpan) -> (&RustcSpan, Option<&str>) {
    let mut current = span;
    let mut macro_name: Option<&str> = None;
    while let Some(exp) = current.expansion.as_deref() {
        if macro_name.is_none() {
            macro_name = Some(exp.macro_name.as_str());
        }
        current = exp.call_site.as_ref();
    }
    (current, macro_name)
}

/// Translates a `rustc` diagnostic from lowered `.rs` spans back to `.vr` spans.
///
/// Rules:
/// - Preserves all primary and secondary spans.
/// - Macro expansions and `SegmentKind::Opaque` hits map to the call-site `.vr` span
///   and append a diagnostic note explaining the macro origin.
/// - Machine-applicable `suggested_replacement` is retained ONLY when the span maps
///   strictly inside a single `SegmentKind::Copied` segment whose `.vr` and `.rs`
///   slices are byte-identical.
#[must_use]
pub fn map_rustc_diagnostic(
    diag: &RustcDiagnostic,
    span_map: &SpanMap,
    vr_source: &str,
    rs_source: &str,
) -> Diagnostic {
    let mut mapped_spans = Vec::with_capacity(diag.spans.len());
    let mut notes = Vec::new();
    let mut macro_note_added = false;

    for rspan in &diag.spans {
        let (target_span, expanded_macro) = outermost_call_site(rspan);
        let rs_byte_span = Span::new(target_span.byte_start, target_span.byte_end);
        let projected = span_map.rs_to_vr(rs_byte_span);

        let is_macro_or_opaque = expanded_macro.is_some()
            || projected.from_opaque
            || projected.kind == SegmentKind::Opaque;

        if is_macro_or_opaque && !macro_note_added {
            let note = match expanded_macro {
                Some(name) => format!(
                    "diagnostic originated inside macro expansion `{name}`; mapped to call site"
                ),
                None => String::from(
                    "diagnostic originated inside an opaque Rust attribute or macro; mapped to call site",
                ),
            };
            notes.push(note);
            macro_note_added = true;
        }

        let suggestion = if !is_macro_or_opaque && projected.single_copied_segment {
            rspan
                .suggested_replacement
                .as_ref()
                .and_then(|replacement| {
                    let vr_slice = vr_source.get(projected.vr_span.start..projected.vr_span.end)?;
                    let rs_slice = rs_source.get(rs_byte_span.start..rs_byte_span.end)?;
                    if vr_slice == rs_slice {
                        Some(replacement.clone())
                    } else {
                        None
                    }
                })
        } else {
            None
        };

        mapped_spans.push(DiagnosticSpan {
            span: projected.vr_span,
            is_primary: rspan.is_primary,
            label: rspan.label.clone(),
            suggestion,
        });
    }

    Diagnostic {
        origin: DiagnosticOrigin::Rustc,
        level: diag.level,
        code: diag.code.clone(),
        message: diag.message.clone(),
        spans: mapped_spans,
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SPAN_MAP_SCHEMA_VERSION, SpanMapError, SpanMapHeader, SpanSegment, digest_bytes};

    fn make_map(vr: &str, rs: &str, segments: Vec<SpanSegment>) -> Result<SpanMap, SpanMapError> {
        let header = SpanMapHeader {
            schema_version: SPAN_MAP_SCHEMA_VERSION,
            source_digest: digest_bytes(vr.as_bytes()),
            lowered_digest: digest_bytes(rs.as_bytes()),
            source_len: vr.len(),
            rs_len: rs.len(),
        };
        SpanMap::new(header, segments)
    }

    #[test]
    fn preserves_multi_span_and_filters_suggestions() -> Result<(), SpanMapError> {
        // vr: "Dim x = count\n"
        // rs: "let x = count;\n"
        let vr = "Dim x = count\n";
        let rs = "let x = count;\n";
        let map = make_map(
            vr,
            rs,
            vec![
                SpanSegment {
                    gen_start: 0,
                    gen_end: 3,
                    orig_start: 0,
                    orig_end: 3,
                    kind: SegmentKind::Rewritten,
                    anchor_start: 0,
                },
                SpanSegment {
                    gen_start: 4,
                    gen_end: 13,
                    orig_start: 4,
                    orig_end: 13,
                    kind: SegmentKind::Copied,
                    anchor_start: 4,
                },
                SpanSegment {
                    gen_start: 13,
                    gen_end: 14,
                    orig_start: 13,
                    orig_end: 13,
                    kind: SegmentKind::Synthetic,
                    anchor_start: 13,
                },
            ],
        )?;

        let diag = RustcDiagnostic {
            level: DiagnosticLevel::Error,
            code: Some(String::from("E0425")),
            message: String::from("cannot find value `count` in this scope"),
            spans: vec![
                // Primary on copied "count" -> suggestion kept
                RustcSpan {
                    byte_start: 8,
                    byte_end: 13,
                    is_primary: true,
                    label: Some(String::from("not found in this scope")),
                    suggested_replacement: Some(String::from("counter")),
                    expansion: None,
                },
                // Secondary on rewritten "let" -> suggestion suppressed
                RustcSpan {
                    byte_start: 0,
                    byte_end: 3,
                    is_primary: false,
                    label: Some(String::from("binding declared here")),
                    suggested_replacement: Some(String::from("let mut")),
                    expansion: None,
                },
            ],
        };

        let mapped = map_rustc_diagnostic(&diag, &map, vr, rs);
        assert_eq!(mapped.origin, DiagnosticOrigin::Rustc);
        assert_eq!(mapped.spans.len(), 2);
        assert_eq!(mapped.spans[0].span, Span::new(8, 13));
        assert_eq!(mapped.spans[0].suggestion.as_deref(), Some("counter"));
        assert_eq!(mapped.spans[1].span, Span::new(0, 3));
        assert_eq!(mapped.spans[1].suggestion, None);
        assert!(mapped.notes.is_empty());
        Ok(())
    }

    #[test]
    fn maps_macro_expansion_to_opaque_call_site_with_note() -> Result<(), SpanMapError> {
        let vr = "println!(\"{}\", missing)\n";
        let rs = "println!(\"{}\", missing);\n";
        let map = make_map(
            vr,
            rs,
            vec![SpanSegment {
                gen_start: 0,
                gen_end: 23,
                orig_start: 0,
                orig_end: 23,
                kind: SegmentKind::Opaque,
                anchor_start: 0,
            }],
        )?;

        let diag = RustcDiagnostic {
            level: DiagnosticLevel::Error,
            code: Some(String::from("E0425")),
            message: String::from("cannot find value `missing`"),
            spans: vec![RustcSpan {
                byte_start: 15,
                byte_end: 22,
                is_primary: true,
                label: Some(String::from("not found")),
                suggested_replacement: Some(String::from("existing")),
                expansion: Some(Box::new(RustcExpansion {
                    macro_name: String::from("println!"),
                    call_site: Box::new(RustcSpan {
                        byte_start: 0,
                        byte_end: 23,
                        is_primary: true,
                        label: None,
                        suggested_replacement: None,
                        expansion: None,
                    }),
                })),
            }],
        };

        let mapped = map_rustc_diagnostic(&diag, &map, vr, rs);
        assert_eq!(mapped.spans.len(), 1);
        assert_eq!(mapped.spans[0].span, Span::new(0, 23));
        assert_eq!(mapped.spans[0].suggestion, None);
        assert_eq!(mapped.notes.len(), 1);
        assert!(mapped.notes[0].contains("println!"));
        Ok(())
    }
}
