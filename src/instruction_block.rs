// SPDX-License-Identifier: CPAL-1.0
// Copyright (c) 2026 Selçuk Öztürk.
// This file is subject to the Common Public Attribution License Version 1.0 (CPAL-1.0).
// See the LICENSE file in the repository root for full terms, including Exhibit A and Exhibit B.

//! Byte-level marker blocks shared by bootstrap and namespace instruction files.

use std::ops::Range;

/// A marker block's position in one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block<M> {
    /// No start or end marker line.
    None,
    /// One start line and one end line, with the end after the start.
    Complete(BlockSpan<M>),
    /// Any other marker arrangement.
    Misconfigured,
}

/// Where a complete block sits in a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockSpan<M> {
    /// What the start line carries besides its shared prefix and suffix.
    pub marker: M,
    /// Byte offset of the start line's first byte.
    pub start: usize,
    /// Byte offset just past the end line and its line ending, or the end of the file.
    pub end: usize,
    /// The bytes between the two lines.
    body: Range<usize>,
}

impl<M> BlockSpan<M> {
    /// The bytes written between the marker lines.
    pub fn body<'a>(&self, content: &'a [u8]) -> &'a [u8] {
        &content[self.body.clone()]
    }
}

/// One line of a file: its bytes without the line ending, and the byte spans around it.
struct Line<'a> {
    start: usize,
    next: usize,
    text: &'a [u8],
}

struct Lines<'a> {
    content: &'a [u8],
    offset: usize,
}

fn lines(content: &[u8]) -> Lines<'_> {
    Lines { content, offset: 0 }
}

impl<'a> Iterator for Lines<'a> {
    type Item = Line<'a>;

    fn next(&mut self) -> Option<Line<'a>> {
        if self.offset >= self.content.len() {
            return None;
        }
        let start = self.offset;
        let newline = self.content[start..].iter().position(|&b| b == b'\n');
        let next = newline.map_or(self.content.len(), |i| start + i + 1);
        let mut text = &self.content[start..newline.map_or(self.content.len(), |i| i + start)];
        if text.last() == Some(&b'\r') {
            text = &text[..text.len() - 1];
        }
        self.offset = next;
        Some(Line { start, next, text })
    }
}

/// Scans a file for one start marker and one end marker.
///
/// `parse_start` returns the marker data carried by a valid start line. The scan reuses the bootstrap rules: one
/// trailing carriage return is ignored, and any arrangement other than none or one start followed by one end is
/// misconfigured.
pub fn scan<M>(content: &[u8], parse_start: impl Fn(&[u8]) -> Option<M>, end_marker: &[u8]) -> Block<M> {
    let mut starts: Vec<(usize, usize, M)> = Vec::new();
    let mut ends: Vec<(usize, usize)> = Vec::new();
    for line in lines(content) {
        if let Some(marker) = parse_start(line.text) {
            starts.push((line.start, line.next, marker));
        } else if line.text == end_marker {
            ends.push((line.start, line.next));
        }
    }
    if starts.is_empty() && ends.is_empty() {
        return Block::None;
    }
    if starts.len() != 1 || ends.len() != 1 {
        return Block::Misconfigured;
    }
    let Some((start, body_start, marker)) = starts.pop() else {
        return Block::Misconfigured;
    };
    let Some((body_end, end)) = ends.pop() else {
        return Block::Misconfigured;
    };
    if body_end <= start || body_start > body_end || end < body_end {
        return Block::Misconfigured;
    }
    Block::Complete(BlockSpan {
        marker,
        start,
        end,
        body: body_start..body_end,
    })
}

/// Whether a file contains a line that [`scan`] would read as a start or end marker.
pub fn has_marker_line(content: &[u8], parse_start: impl Fn(&[u8]) -> Option<()>, end_marker: &[u8]) -> bool {
    lines(content).any(|line| parse_start(line.text).is_some() || line.text == end_marker)
}

/// The bytes written between the marker lines: `payload` with a final newline when it has none.
pub fn block_body(payload: &[u8]) -> Vec<u8> {
    let mut body = payload.to_vec();
    if !body.ends_with(b"\n") {
        body.push(b'\n');
    }
    body
}

/// The two marker lines around `payload`, ending with a newline.
pub fn render_block(start_line: &[u8], end_marker: &[u8], payload: &[u8]) -> Vec<u8> {
    let body = block_body(payload);
    let mut out = Vec::with_capacity(start_line.len() + body.len() + end_marker.len() + 2);
    out.extend_from_slice(start_line);
    out.push(b'\n');
    out.extend_from_slice(&body);
    out.extend_from_slice(end_marker);
    out.push(b'\n');
    out
}

/// `content` with the block appended. A newline goes between the two when `content` does not end with one.
pub fn append_block(content: &[u8], start_line: &[u8], end_marker: &[u8], payload: &[u8]) -> Vec<u8> {
    let block = render_block(start_line, end_marker, payload);
    let mut out = Vec::with_capacity(content.len() + block.len() + 1);
    out.extend_from_slice(content);
    if !content.is_empty() && !content.ends_with(b"\n") {
        out.push(b'\n');
    }
    out.extend_from_slice(&block);
    out
}

/// `content` with the complete block at `span` replaced. The text before and after keeps its bytes.
pub fn replace_block<M>(
    content: &[u8],
    span: &BlockSpan<M>,
    start_line: &[u8],
    end_marker: &[u8],
    payload: &[u8],
) -> Vec<u8> {
    let block = render_block(start_line, end_marker, payload);
    let mut out = Vec::with_capacity(content.len() + block.len());
    out.extend_from_slice(&content[..span.start]);
    out.extend_from_slice(&block);
    out.extend_from_slice(&content[span.end..]);
    out
}

/// `content` with the complete block at `span` deleted. The text before and after keeps its bytes.
pub fn remove_block<M>(content: &[u8], span: &BlockSpan<M>) -> Vec<u8> {
    let mut out = Vec::with_capacity(content.len() - (span.end - span.start));
    out.extend_from_slice(&content[..span.start]);
    out.extend_from_slice(&content[span.end..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(line: &[u8]) -> Option<String> {
        line.strip_prefix(b"<!-- test start=")
            .and_then(|rest| rest.strip_suffix(b" -->"))
            .map(|value| String::from_utf8_lossy(value).into_owned())
    }

    const END: &[u8] = b"<!-- test end -->";

    #[test]
    fn scan_and_byte_helpers_keep_surrounding_text() {
        let rendered = render_block(b"<!-- test start=marker -->", END, b"body");
        let content = [b"before\r\n".as_slice(), &rendered, b"after\r\n".as_slice()].concat();
        let Block::Complete(span) = scan(&content, start, END) else {
            panic!("expected a complete block");
        };
        assert_eq!(span.marker, "marker");
        assert_eq!(span.body(&content), b"body\n");
        let replaced = replace_block(&content, &span, b"<!-- test start=next -->", END, b"new");
        assert!(replaced.starts_with(b"before\r\n<!-- test start=next -->\nnew\n<!-- test end -->\nafter\r\n"));
        assert_eq!(remove_block(&content, &span), b"before\r\nafter\r\n".as_slice());
    }

    #[test]
    fn marker_detection_and_bad_arrangements_follow_the_shared_rules() {
        assert!(has_marker_line(
            b"hello\n<!-- test end -->\n",
            |line| start(line).map(|_| ()),
            END
        ));
        assert!(!has_marker_line(b"hello\n", |line| start(line).map(|_| ()), END));
        assert!(matches!(scan(b"<!-- test end -->\n", start, END), Block::Misconfigured));
        assert!(matches!(
            scan(b"<!-- test end -->\n<!-- test start=x -->\n", start, END),
            Block::Misconfigured
        ));
    }
}
