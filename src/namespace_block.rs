// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Selçuk Öztürk.
// This file is subject to the Common Public Attribution License Version 1.0 (CPAL-1.0).
// See the LICENSE file in the repository root for full terms, including Exhibit A and Exhibit B.

//! Namespace marker blocks in project instruction files.

use crate::harness::FileState;
use crate::hash::sha256_hex;
use crate::instruction_block as block_impl;

pub const START_PREFIX: &[u8] = b"<!-- recognitor namespace=";
pub const START_SUFFIX: &[u8] = b" -->";
pub const END_MARKER: &[u8] = b"<!-- recognitor namespace end -->";
const SHA_SEPARATOR: &str = " sha=";

/// What the namespace start line carries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marker {
    /// Namespace as stored in the marker.
    pub ns: String,
    /// The 64 hex digits from the start line.
    pub stamp: String,
}

/// A namespace block in one file.
pub type Block = block_impl::Block<Marker>;

/// Where a complete namespace block sits in a file.
pub type BlockSpan = block_impl::BlockSpan<Marker>;

/// Scans the marker lines of one instruction file.
pub fn block(content: &[u8]) -> Block {
    block_impl::scan(content, parse_start_line, END_MARKER)
}

fn parse_start_line(line: &[u8]) -> Option<Marker> {
    if !line.starts_with(START_PREFIX) || !line.ends_with(START_SUFFIX) {
        return None;
    }
    let body = &line[START_PREFIX.len()..line.len() - START_SUFFIX.len()];
    let body = std::str::from_utf8(body).ok()?;
    let (ns, stamp) = body.rsplit_once(SHA_SEPARATOR)?;
    if ns.is_empty() || stamp.len() != 64 || !stamp.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(Marker {
        ns: ns.to_string(),
        stamp: stamp.to_string(),
    })
}

/// Whether `content` holds a line that [`block`] would read as a start or end marker.
pub fn has_marker_line(content: &[u8]) -> bool {
    block_impl::has_marker_line(content, |line| parse_start_line(line).map(|_| ()), END_MARKER)
}

fn start_line(ns: &str, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(START_PREFIX.len() + ns.len() + START_SUFFIX.len() + 76);
    out.extend_from_slice(START_PREFIX);
    out.extend_from_slice(ns.as_bytes());
    out.extend_from_slice(SHA_SEPARATOR.as_bytes());
    out.extend_from_slice(sha256_hex(body).as_bytes());
    out.extend_from_slice(START_SUFFIX);
    out
}

/// The two marker lines around `payload`, ending with a newline.
pub fn render_block(ns: &str, payload: &[u8]) -> Vec<u8> {
    let body = block_impl::block_body(payload);
    block_impl::render_block(&start_line(ns, &body), END_MARKER, payload)
}

/// `content` with the block appended.
pub fn append_block(content: &[u8], ns: &str, payload: &[u8]) -> Vec<u8> {
    let body = block_impl::block_body(payload);
    block_impl::append_block(content, &start_line(ns, &body), END_MARKER, payload)
}

/// `content` with the complete block at `span` replaced.
pub fn replace_block(content: &[u8], span: &BlockSpan, ns: &str, payload: &[u8]) -> Vec<u8> {
    let body = block_impl::block_body(payload);
    block_impl::replace_block(content, span, &start_line(ns, &body), END_MARKER, payload)
}

/// `content` with the complete block at `span` deleted.
pub fn remove_block(content: &[u8], span: &BlockSpan) -> Vec<u8> {
    block_impl::remove_block(content, span)
}

/// Classifies one file against the canonical namespace and its current payload.
pub fn classify_bytes(content: &[u8], ns: &str, payload: &[u8]) -> FileState {
    match block(content) {
        Block::None => FileState::BlockAbsent,
        Block::Misconfigured => FileState::Misconfigured,
        Block::Complete(span) => {
            let body_hash = sha256_hex(span.body(content));
            let stamp_ok = span.marker.stamp.eq_ignore_ascii_case(&body_hash);
            let payload_ok = body_hash == sha256_hex(&block_impl::block_body(payload));
            let ns_ok = span.marker.ns == ns;
            if stamp_ok && payload_ok && ns_ok {
                FileState::UpToDate
            } else {
                FileState::OutOfDate
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAYLOAD: &[u8] = b"# Project\n\nPass ns: \"project\" to search.\n";

    #[test]
    fn marker_round_trip_carries_namespace_and_stamp() {
        let file = render_block("Project One", PAYLOAD);
        let Block::Complete(span) = block(&file) else {
            panic!("expected a complete block");
        };
        assert_eq!(span.marker.ns, "Project One");
        assert_eq!(span.marker.stamp, sha256_hex(PAYLOAD));
        assert_eq!(span.body(&file), PAYLOAD);
        assert_eq!(classify_bytes(&file, "Project One", PAYLOAD), FileState::UpToDate);
    }

    #[test]
    fn namespace_or_payload_changes_are_out_of_date() {
        let file = render_block("Project", PAYLOAD);
        assert_eq!(classify_bytes(&file, "project", PAYLOAD), FileState::OutOfDate);
        assert_eq!(classify_bytes(&file, "Project", b"# Other\n"), FileState::OutOfDate);

        let wrong = format!(
            "<!-- recognitor namespace=Project sha={} -->\n{}<!-- recognitor namespace end -->\n",
            "0".repeat(64),
            String::from_utf8_lossy(PAYLOAD)
        );
        assert_eq!(
            classify_bytes(wrong.as_bytes(), "Project", PAYLOAD),
            FileState::OutOfDate
        );
    }

    #[test]
    fn replace_and_remove_keep_surrounding_bytes() {
        let rendered = render_block("Project", PAYLOAD);
        let file = [b"before\r\n".as_slice(), &rendered, b"after\r\n".as_slice()].concat();
        let Block::Complete(span) = block(&file) else {
            panic!("expected a complete block");
        };
        let replaced = replace_block(&file, &span, "Other", b"new\n");
        assert!(replaced.starts_with(b"before\r\n<!-- recognitor namespace=Other "));
        assert!(replaced.ends_with(b"<!-- recognitor namespace end -->\nafter\r\n"));
        assert_eq!(remove_block(&file, &span), b"before\r\nafter\r\n".as_slice());
    }

    #[test]
    fn a_crlf_body_does_not_match_an_lf_payload() {
        let crlf = String::from_utf8_lossy(PAYLOAD).replace('\n', "\r\n");
        let stamp = sha256_hex(crlf.as_bytes());
        let file =
            format!("<!-- recognitor namespace=Project sha={stamp} -->\r\n{crlf}<!-- recognitor namespace end -->\r\n");
        assert_eq!(
            classify_bytes(file.as_bytes(), "Project", PAYLOAD),
            FileState::OutOfDate
        );
    }

    #[test]
    fn marker_detection_handles_bad_shapes_and_payload_lines() {
        assert!(has_marker_line(&render_block("Project", PAYLOAD)));
        assert!(!has_marker_line(b"no markers\n"));
        assert_eq!(
            classify_bytes(b"<!-- recognitor namespace end -->\n", "Project", PAYLOAD),
            FileState::Misconfigured
        );
        assert_eq!(
            classify_bytes(b"<!-- recognitor namespace=Project sha=abc -->\n", "Project", PAYLOAD),
            FileState::BlockAbsent
        );
    }
}
