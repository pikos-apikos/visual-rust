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
    pub file_name: Option<String>,
    pub byte_start: usize,
    pub byte_end: usize,
    pub is_primary: bool,
    pub label: Option<String>,
    pub suggested_replacement: Option<String>,
    pub expansion: Option<Box<RustcExpansion>>,
}

/// Minimal representation of a child note/help diagnostic emitted by `rustc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustcChild {
    pub level: DiagnosticLevel,
    pub message: String,
    pub spans: Vec<RustcSpan>,
}

/// Minimal representation of a `rustc --message-format=json` diagnostic record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RustcDiagnostic {
    pub level: DiagnosticLevel,
    pub code: Option<String>,
    pub message: String,
    pub spans: Vec<RustcSpan>,
    pub children: Vec<RustcChild>,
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

fn span_matches_target(span: &RustcSpan, target_rs_file: Option<&str>) -> bool {
    match (target_rs_file, span.file_name.as_deref()) {
        (Some(target), Some(file)) => file == target,
        _ => true,
    }
}

/// Translates a `rustc` diagnostic from lowered `.rs` spans back to `.vr` spans.
///
/// Convenience wrapper that maps all spans without filtering by `file_name`.
#[must_use]
pub fn map_rustc_diagnostic(
    diag: &RustcDiagnostic,
    span_map: &SpanMap,
    vr_source: &str,
    rs_source: &str,
) -> Diagnostic {
    map_rustc_diagnostic_for_file(diag, span_map, vr_source, rs_source, None)
}

/// Translates a `rustc` diagnostic from lowered `.rs` spans back to `.vr` spans,
/// filtering external-file spans so foreign byte offsets are never projected into
/// the user's `.vr` file.
///
/// Rules:
/// - Only spans whose `file_name` matches `target_rs_file` (when provided) are projected
///   through `SpanMap`; external-file spans are preserved as passthrough notes.
/// - Child diagnostics with spans in `target_rs_file` are projected as secondary spans;
///   child diagnostics without local spans are preserved as notes.
/// - Macro expansions and `SegmentKind::Opaque` hits map to the call-site `.vr` span
///   and append a diagnostic note explaining the macro origin.
/// - Machine-applicable `suggested_replacement` is retained ONLY when the span maps
///   strictly inside a single `SegmentKind::Copied` segment whose `.vr` and `.rs`
///   slices are byte-identical.
#[must_use]
pub fn map_rustc_diagnostic_for_file(
    diag: &RustcDiagnostic,
    span_map: &SpanMap,
    vr_source: &str,
    rs_source: &str,
    target_rs_file: Option<&str>,
) -> Diagnostic {
    let mut mapped_spans = Vec::with_capacity(diag.spans.len());
    let mut notes = Vec::new();
    let mut macro_note_added = false;
    let mut opaque_note_added = false;

    for rspan in &diag.spans {
        let (target_span, expanded_macro) = outermost_call_site(rspan);
        if !span_matches_target(target_span, target_rs_file) {
            let ext_file = target_span.file_name.as_deref().unwrap_or("<external>");
            let label = rspan
                .label
                .as_deref()
                .unwrap_or("referenced in external file");
            notes.push(format!("external location ({ext_file}): {label}"));
            continue;
        }

        let rs_byte_span = Span::new(target_span.byte_start, target_span.byte_end);
        let projected = span_map.rs_to_vr(rs_byte_span);

        let is_macro = expanded_macro.is_some();
        let is_opaque = projected.from_opaque || projected.kind == SegmentKind::Opaque;
        let is_macro_or_opaque = is_macro || is_opaque;

        if let Some(name) = expanded_macro {
            if !macro_note_added {
                notes.push(format!(
                    "diagnostic originated inside macro expansion `{name}`; mapped to call site"
                ));
                macro_note_added = true;
            }
        } else if is_opaque && !opaque_note_added {
            notes.push(String::from(
                "diagnostic originated inside an opaque Rust attribute or macro; mapped to call site",
            ));
            opaque_note_added = true;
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

    for child in &diag.children {
        let level_prefix = match child.level {
            DiagnosticLevel::Help => "help",
            DiagnosticLevel::Note => "note",
            DiagnosticLevel::Warning => "warning",
            DiagnosticLevel::Error => "error",
        };
        let mut attached_local_span = false;
        for cspan in &child.spans {
            let (target_span, _) = outermost_call_site(cspan);
            if span_matches_target(target_span, target_rs_file) {
                let rs_byte_span = Span::new(target_span.byte_start, target_span.byte_end);
                let projected = span_map.rs_to_vr(rs_byte_span);
                let label = match &cspan.label {
                    Some(l) if !l.is_empty() => format!("{level_prefix}: {} ({l})", child.message),
                    _ => format!("{level_prefix}: {}", child.message),
                };
                mapped_spans.push(DiagnosticSpan {
                    span: projected.vr_span,
                    is_primary: false,
                    label: Some(label),
                    suggestion: None,
                });
                attached_local_span = true;
            }
        }
        if !attached_local_span {
            notes.push(format!("{level_prefix}: {}", child.message));
        }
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
                RustcSpan {
                    file_name: None,
                    byte_start: 8,
                    byte_end: 13,
                    is_primary: true,
                    label: Some(String::from("not found in this scope")),
                    suggested_replacement: Some(String::from("counter")),
                    expansion: None,
                },
                RustcSpan {
                    file_name: None,
                    byte_start: 0,
                    byte_end: 3,
                    is_primary: false,
                    label: Some(String::from("binding declared here")),
                    suggested_replacement: Some(String::from("let mut")),
                    expansion: None,
                },
            ],
            children: Vec::new(),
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
                file_name: None,
                byte_start: 15,
                byte_end: 22,
                is_primary: true,
                label: Some(String::from("not found")),
                suggested_replacement: Some(String::from("existing")),
                expansion: Some(Box::new(RustcExpansion {
                    macro_name: String::from("println!"),
                    call_site: Box::new(RustcSpan {
                        file_name: None,
                        byte_start: 0,
                        byte_end: 23,
                        is_primary: true,
                        label: None,
                        suggested_replacement: None,
                        expansion: None,
                    }),
                })),
            }],
            children: Vec::new(),
        };

        let mapped = map_rustc_diagnostic(&diag, &map, vr, rs);
        assert_eq!(mapped.spans.len(), 1);
        assert_eq!(mapped.spans[0].span, Span::new(0, 23));
        assert_eq!(mapped.spans[0].suggestion, None);
        assert_eq!(mapped.notes.len(), 1);
        assert!(mapped.notes[0].contains("println!"));
        Ok(())
    }

    #[test]
    fn external_file_spans_are_not_projected_into_vr_and_child_spans_are_mapped()
    -> Result<(), SpanMapError> {
        let vr = "Dim x = 1\n";
        let rs = "let x = 1;\n";
        let map = make_map(
            vr,
            rs,
            vec![SpanSegment {
                gen_start: 4,
                gen_end: 9,
                orig_start: 4,
                orig_end: 9,
                kind: SegmentKind::Copied,
                anchor_start: 4,
            }],
        )?;

        let diag = RustcDiagnostic {
            level: DiagnosticLevel::Error,
            code: Some(String::from("E0277")),
            message: String::from("trait bound not satisfied"),
            spans: vec![
                RustcSpan {
                    file_name: Some(String::from("module.rs")),
                    byte_start: 4,
                    byte_end: 5,
                    is_primary: true,
                    label: Some(String::from("here")),
                    suggested_replacement: None,
                    expansion: None,
                },
                RustcSpan {
                    file_name: Some(String::from("/rustc/std/src/lib.rs")),
                    byte_start: 9999,
                    byte_end: 10010,
                    is_primary: false,
                    label: Some(String::from("required by bound in std")),
                    suggested_replacement: None,
                    expansion: None,
                },
            ],
            children: vec![RustcChild {
                level: DiagnosticLevel::Help,
                message: String::from("consider changing binding"),
                spans: vec![RustcSpan {
                    file_name: Some(String::from("module.rs")),
                    byte_start: 8,
                    byte_end: 9,
                    is_primary: false,
                    label: Some(String::from("this value")),
                    suggested_replacement: None,
                    expansion: None,
                }],
            }],
        };

        let mapped = map_rustc_diagnostic_for_file(&diag, &map, vr, rs, Some("module.rs"));
        // 1 primary span + 1 mapped local child span; external span excluded from spans[]
        assert_eq!(mapped.spans.len(), 2);
        assert_eq!(mapped.spans[0].span, Span::new(4, 5));
        assert_eq!(mapped.spans[1].span, Span::new(8, 9));
        assert!(
            mapped.spans[1]
                .label
                .as_deref()
                .is_some_and(|l| l.contains("consider changing binding"))
        );
        // External-file span preserved as passthrough note
        assert_eq!(mapped.notes.len(), 1);
        assert!(mapped.notes[0].contains("/rustc/std/src/lib.rs"));
        assert!(mapped.notes[0].contains("required by bound in std"));
        Ok(())
    }
}
