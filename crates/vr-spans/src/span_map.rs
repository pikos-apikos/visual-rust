use crate::Span;

pub const SPAN_MAP_SCHEMA_VERSION: u32 = 1;

/// Classification of how a generated `.rs` byte range relates to `.vr` source.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SegmentKind {
    /// Verbatim copied token or slice (eligible for exact sub-offset projection and suggestions).
    Copied,
    /// Syntactically rewritten construct (e.g. `Function` -> `fn`, `Self.Item` -> `Self::Item`).
    Rewritten,
    /// Compiler-synthesized delimiter or punctuation (e.g. `;`, `{`, `}`).
    Synthetic,
    /// Opaque Rust island (attributes `#[...]`, function-like macros `path!(...)`).
    Opaque,
}

/// A single deterministic mapping entry from generated `.rs` bytes to original `.vr` bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SpanSegment {
    pub gen_start: usize,
    pub gen_end: usize,
    pub orig_start: usize,
    pub orig_end: usize,
    pub kind: SegmentKind,
    pub anchor_start: usize,
}

impl SpanSegment {
    #[must_use]
    pub const fn gen_span(self) -> Span {
        Span::new(self.gen_start, self.gen_end)
    }

    #[must_use]
    pub const fn orig_span(self) -> Span {
        Span::new(self.orig_start, self.orig_end)
    }
}

/// Metadata header attached to every `SpanMap`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SpanMapHeader {
    pub schema_version: u32,
    pub source_digest: String,
    pub lowered_digest: String,
    pub source_len: usize,
    pub rs_len: usize,
}

/// Result of projecting a `.rs` span back to `.vr`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MappedSpan {
    pub vr_span: Span,
    pub kind: SegmentKind,
    pub single_copied_segment: bool,
    pub from_opaque: bool,
}

/// Validation errors when constructing a `SpanMap`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpanMapError {
    InvalidSegmentBounds {
        index: usize,
    },
    OutOfBoundsGenerated {
        index: usize,
        gen_end: usize,
        rs_len: usize,
    },
    OutOfBoundsSource {
        index: usize,
        orig_end: usize,
        source_len: usize,
    },
    OutOfBoundsAnchor {
        index: usize,
        anchor_start: usize,
        source_len: usize,
    },
    UnsortedOrOverlapping {
        index: usize,
        prev_gen_end: usize,
        gen_start: usize,
    },
}

/// Deterministic, sorted, non-overlapping bidirectional `.vr <-> .rs` span map.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpanMap {
    header: SpanMapHeader,
    segments: Vec<SpanSegment>,
}

impl SpanMap {
    /// Validates and constructs a `SpanMap`.
    ///
    /// # Errors
    /// Returns a `SpanMapError` if any segment is inverted, out of bounds, unsorted, or overlapping.
    pub fn new(header: SpanMapHeader, segments: Vec<SpanSegment>) -> Result<Self, SpanMapError> {
        let mut prev_gen_end: Option<usize> = None;
        for (index, seg) in segments.iter().enumerate() {
            if seg.gen_end < seg.gen_start || seg.orig_end < seg.orig_start {
                return Err(SpanMapError::InvalidSegmentBounds { index });
            }
            if seg.gen_end > header.rs_len {
                return Err(SpanMapError::OutOfBoundsGenerated {
                    index,
                    gen_end: seg.gen_end,
                    rs_len: header.rs_len,
                });
            }
            if seg.orig_end > header.source_len {
                return Err(SpanMapError::OutOfBoundsSource {
                    index,
                    orig_end: seg.orig_end,
                    source_len: header.source_len,
                });
            }
            if seg.anchor_start > header.source_len {
                return Err(SpanMapError::OutOfBoundsAnchor {
                    index,
                    anchor_start: seg.anchor_start,
                    source_len: header.source_len,
                });
            }
            if let Some(prev_end) = prev_gen_end
                && seg.gen_start < prev_end
            {
                return Err(SpanMapError::UnsortedOrOverlapping {
                    index,
                    prev_gen_end: prev_end,
                    gen_start: seg.gen_start,
                });
            }
            prev_gen_end = Some(seg.gen_end);
        }

        Ok(Self { header, segments })
    }

    #[must_use]
    pub fn header(&self) -> &SpanMapHeader {
        &self.header
    }

    #[must_use]
    pub fn segments(&self) -> &[SpanSegment] {
        &self.segments
    }

    /// Projects a byte span in generated `.rs` back to a byte span in original `.vr`.
    #[must_use]
    pub fn rs_to_vr(&self, rs_span: Span) -> MappedSpan {
        if self.segments.is_empty() || rs_span.start >= self.header.rs_len {
            return MappedSpan {
                vr_span: Span::point(self.header.source_len),
                kind: SegmentKind::Synthetic,
                single_copied_segment: false,
                from_opaque: false,
            };
        }

        let clamped = rs_span.clamp_to(self.header.rs_len);

        // Collect all segments overlapping `clamped` (or containing a zero-width point).
        let mut overlapping: Vec<&SpanSegment> = Vec::new();
        for seg in &self.segments {
            let overlaps = if clamped.is_empty() {
                clamped.start >= seg.gen_start && clamped.start < seg.gen_end
                    || (seg.gen_start == seg.gen_end && clamped.start == seg.gen_start)
            } else {
                seg.gen_start < clamped.end && clamped.start < seg.gen_end
            };
            if overlaps {
                overlapping.push(seg);
            }
        }

        if overlapping.is_empty() {
            // Fall back to nearest preceding segment's anchor or EOF.
            let anchor = self
                .segments
                .iter()
                .rev()
                .find(|seg| seg.gen_end <= clamped.start)
                .map_or(self.header.source_len, |seg| seg.anchor_start);
            return MappedSpan {
                vr_span: Span::point(anchor.min(self.header.source_len)),
                kind: SegmentKind::Synthetic,
                single_copied_segment: false,
                from_opaque: false,
            };
        }

        if let [only] = overlapping.as_slice() {
            return project_single_segment(clamped, only, self.header.source_len);
        }

        // Multiple segments overlapped: take convex hull of non-synthetic segments.
        let mut hull: Option<Span> = None;
        let mut has_opaque = false;
        let mut anchor_fallback = self.header.source_len;

        for seg in &overlapping {
            if seg.kind == SegmentKind::Opaque {
                has_opaque = true;
            }
            if seg.kind != SegmentKind::Synthetic {
                let s = seg.orig_span();
                hull = Some(match hull {
                    Some(existing) => existing.merge(s),
                    None => s,
                });
            } else {
                anchor_fallback = anchor_fallback.min(seg.anchor_start);
            }
        }

        let vr_span = hull
            .unwrap_or_else(|| Span::point(anchor_fallback))
            .clamp_to(self.header.source_len);
        let kind = if has_opaque {
            SegmentKind::Opaque
        } else if hull.is_some() {
            SegmentKind::Rewritten
        } else {
            SegmentKind::Synthetic
        };

        MappedSpan {
            vr_span,
            kind,
            single_copied_segment: false,
            from_opaque: has_opaque,
        }
    }

    /// Projects a byte span in original `.vr` forward to a byte span in generated `.rs`.
    #[must_use]
    pub fn vr_to_rs(&self, vr_span: Span) -> Option<Span> {
        let clamped = vr_span.clamp_to(self.header.source_len);
        let mut hull: Option<Span> = None;

        for seg in &self.segments {
            if seg.kind == SegmentKind::Synthetic {
                continue;
            }
            let overlaps = if clamped.is_empty() {
                clamped.start >= seg.orig_start && clamped.start < seg.orig_end
            } else {
                seg.orig_start < clamped.end && clamped.start < seg.orig_end
            };
            if overlaps {
                let gen_span = seg.gen_span();
                hull = Some(match hull {
                    Some(existing) => existing.merge(gen_span),
                    None => gen_span,
                });
            }
        }

        hull
    }
}

fn project_single_segment(rs_span: Span, seg: &SpanSegment, source_len: usize) -> MappedSpan {
    match seg.kind {
        SegmentKind::Copied => {
            let gen_len = seg.gen_end.saturating_sub(seg.gen_start);
            let orig_len = seg.orig_end.saturating_sub(seg.orig_start);
            let strictly_inside = rs_span.start >= seg.gen_start && rs_span.end <= seg.gen_end;
            if strictly_inside && gen_len == orig_len {
                let rel_start = rs_span.start.saturating_sub(seg.gen_start);
                let rel_end = rs_span.end.saturating_sub(seg.gen_start);
                let vr_span = Span::new(
                    seg.orig_start.saturating_add(rel_start),
                    seg.orig_start.saturating_add(rel_end),
                )
                .clamp_to(source_len);
                MappedSpan {
                    vr_span,
                    kind: SegmentKind::Copied,
                    single_copied_segment: true,
                    from_opaque: false,
                }
            } else {
                MappedSpan {
                    vr_span: seg.orig_span().clamp_to(source_len),
                    kind: SegmentKind::Copied,
                    single_copied_segment: false,
                    from_opaque: false,
                }
            }
        }
        SegmentKind::Rewritten => MappedSpan {
            vr_span: seg.orig_span().clamp_to(source_len),
            kind: SegmentKind::Rewritten,
            single_copied_segment: false,
            from_opaque: false,
        },
        SegmentKind::Synthetic => MappedSpan {
            vr_span: Span::point(seg.anchor_start.min(source_len)),
            kind: SegmentKind::Synthetic,
            single_copied_segment: false,
            from_opaque: false,
        },
        SegmentKind::Opaque => MappedSpan {
            vr_span: seg.orig_span().clamp_to(source_len),
            kind: SegmentKind::Opaque,
            single_copied_segment: false,
            from_opaque: true,
        },
    }
}

/// Deterministic FNV-1a 64-bit hex digest (std-only, zero external dependencies).
#[must_use]
pub fn digest_bytes(bytes: &[u8]) -> String {
    const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
    const PRIME: u64 = 0x0100_0000_01b3;

    let mut hash = OFFSET_BASIS;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(PRIME);
    }
    format!("fnv1a64:{hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_map(vr: &str, rs: &str, segments: Vec<SpanSegment>) -> Result<SpanMap, SpanMapError> {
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
    fn copied_segment_projects_sub_offsets_and_reverses() -> Result<(), SpanMapError> {
        let vr = "Dim value = 42\n";
        let rs = "let value = 42;\n";
        let map = sample_map(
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
                    gen_end: 14,
                    orig_start: 4,
                    orig_end: 14,
                    kind: SegmentKind::Copied,
                    anchor_start: 4,
                },
                SpanSegment {
                    gen_start: 14,
                    gen_end: 15,
                    orig_start: 14,
                    orig_end: 14,
                    kind: SegmentKind::Synthetic,
                    anchor_start: 14,
                },
            ],
        )?;

        // Sub-span "value" inside copied segment
        let mapped = map.rs_to_vr(Span::new(4, 9));
        assert_eq!(mapped.vr_span, Span::new(4, 9));
        assert!(mapped.single_copied_segment);
        assert_eq!(mapped.kind, SegmentKind::Copied);

        // Synthetic ';' maps to anchor
        let synth = map.rs_to_vr(Span::new(14, 15));
        assert_eq!(synth.vr_span, Span::point(14));
        assert_eq!(synth.kind, SegmentKind::Synthetic);

        // Reverse projection
        assert_eq!(map.vr_to_rs(Span::new(4, 9)), Some(Span::new(4, 14)));
        Ok(())
    }

    #[test]
    fn eof_and_out_of_range_clamp_cleanly() -> Result<(), SpanMapError> {
        let vr = "Sub main()\nEnd Sub\n";
        let rs = "fn main() {}\n";
        let map = sample_map(vr, rs, vec![])?;
        let eof = map.rs_to_vr(Span::new(999, 1024));
        assert_eq!(eof.vr_span, Span::point(vr.len()));
        Ok(())
    }

    #[test]
    fn rejects_overlapping_and_out_of_bounds_segments() {
        let header = SpanMapHeader {
            schema_version: SPAN_MAP_SCHEMA_VERSION,
            source_digest: digest_bytes(b"abc"),
            lowered_digest: digest_bytes(b"def"),
            source_len: 3,
            rs_len: 3,
        };
        let overlap = SpanMap::new(
            header.clone(),
            vec![
                SpanSegment {
                    gen_start: 0,
                    gen_end: 2,
                    orig_start: 0,
                    orig_end: 2,
                    kind: SegmentKind::Copied,
                    anchor_start: 0,
                },
                SpanSegment {
                    gen_start: 1,
                    gen_end: 3,
                    orig_start: 1,
                    orig_end: 3,
                    kind: SegmentKind::Copied,
                    anchor_start: 1,
                },
            ],
        );
        assert!(matches!(
            overlap,
            Err(SpanMapError::UnsortedOrOverlapping { index: 1, .. })
        ));

        let oob = SpanMap::new(
            header,
            vec![SpanSegment {
                gen_start: 0,
                gen_end: 5,
                orig_start: 0,
                orig_end: 2,
                kind: SegmentKind::Copied,
                anchor_start: 0,
            }],
        );
        assert!(matches!(
            oob,
            Err(SpanMapError::OutOfBoundsGenerated { index: 0, .. })
        ));
    }

    #[test]
    fn digest_is_deterministic() {
        let d1 = digest_bytes(b"Function add(a: i32) Returns i32\n");
        let d2 = digest_bytes(b"Function add(a: i32) Returns i32\n");
        let d3 = digest_bytes(b"Function add(a: i64) Returns i64\n");
        assert_eq!(d1, d2);
        assert_ne!(d1, d3);
    }
}
