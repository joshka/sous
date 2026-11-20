//! Blanking the parts of Rust source that the source regexes must not see: comments, and the
//! contents of string and char literals.
//!
//! Without this, a check's own patterns (`r"#\[path\s*="`) or a doc example mentioning `unsafe {`
//! count as real code. This is a small lexer, not a parser: it knows how literals and comments are
//! delimited and nothing else, which is all the regexes need.

use std::ops::Range;

/// Returns `text` with comments and literal contents replaced by spaces.
///
/// Byte offsets and line breaks are kept, so line-anchored patterns still work. Delimiters (`"`,
/// `'`, `r#"`) stay, so `reason = "..."` still reads as an attribute with a string argument.
pub(super) fn mask(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if let Some(span) = span_at(bytes, i) {
            copy_blanked(bytes, i, &span, &mut out);
            i = span.end;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A literal or comment starting at some offset: `content` is blanked, the rest is copied.
struct Span {
    /// The bytes to replace with spaces.
    content: Range<usize>,

    /// One past the last byte of the literal or comment, closing delimiter included.
    end: usize,
}

/// Copies `start..span.end`, replacing the content with spaces but keeping newlines.
fn copy_blanked(bytes: &[u8], start: usize, span: &Span, out: &mut Vec<u8>) {
    out.extend_from_slice(&bytes[start..span.content.start]);
    let content = &bytes[span.content.clone()];
    out.extend(
        content
            .iter()
            .map(|&b| if b == b'\n' { b'\n' } else { b' ' }),
    );
    out.extend_from_slice(&bytes[span.content.end..span.end]);
}

/// The literal or comment starting at `i`, if one does.
fn span_at(b: &[u8], i: usize) -> Option<Span> {
    if b[i..].starts_with(b"//") {
        return Some(line_comment(b, i));
    }
    if b[i..].starts_with(b"/*") {
        return Some(block_comment(b, i));
    }
    // A prefix letter in the middle of an identifier (`attr"`) never starts a literal.
    if i > 0 && is_ident(b[i - 1]) {
        return None;
    }
    raw_string(b, i)
        .or_else(|| string(b, i))
        .or_else(|| char_literal(b, i))
}

/// `// ...` up to the end of the line.
fn line_comment(b: &[u8], i: usize) -> Span {
    let end = b[i..]
        .iter()
        .position(|&c| c == b'\n')
        .map_or(b.len(), |n| i + n);
    Span {
        content: i..end,
        end,
    }
}

/// `/* ... */`, which nests in Rust.
fn block_comment(b: &[u8], i: usize) -> Span {
    let mut depth = 0;
    let mut j = i;
    while j < b.len() {
        if b[j..].starts_with(b"/*") {
            depth += 1;
            j += 2;
        } else if b[j..].starts_with(b"*/") {
            depth -= 1;
            j += 2;
            if depth == 0 {
                break;
            }
        } else {
            j += 1;
        }
    }
    let end = j.min(b.len());
    Span {
        content: i..end,
        end,
    }
}

/// `r"..."`, `r#"..."#` and their `b`/`c` forms, which have no escapes.
fn raw_string(b: &[u8], i: usize) -> Option<Span> {
    let mut j = skip_prefix(b, i);
    if b.get(j) != Some(&b'r') {
        return None;
    }
    j += 1;
    let hashes = b[j..].iter().take_while(|&&c| c == b'#').count();
    j += hashes;
    if b.get(j) != Some(&b'"') {
        return None;
    }

    let start = j + 1;
    let closing: Vec<u8> = std::iter::once(b'"')
        .chain(std::iter::repeat_n(b'#', hashes))
        .collect();
    let len = b[start..]
        .windows(closing.len())
        .position(|w| w == closing.as_slice());
    let content_end = len.map_or(b.len(), |n| start + n);
    let end = (content_end + closing.len()).min(b.len());
    Some(Span {
        content: start..content_end,
        end,
    })
}

/// `"..."` and its `b`/`c` forms, with backslash escapes.
fn string(b: &[u8], i: usize) -> Option<Span> {
    let j = skip_prefix(b, i);
    if b.get(j) != Some(&b'"') {
        return None;
    }
    let start = j + 1;
    let content_end = closing_quote(b, start, b'"');
    Some(Span {
        content: start..content_end,
        end: (content_end + 1).min(b.len()),
    })
}

/// `'x'`, `'\n'`, `'\u{1F600}'` and `b'x'`. A lone `'` followed by more than one character is a
/// lifetime or label, not a literal.
fn char_literal(b: &[u8], i: usize) -> Option<Span> {
    let j = if b.get(i) == Some(&b'b') { i + 1 } else { i };
    if b.get(j) != Some(&b'\'') {
        return None;
    }
    let start = j + 1;
    let first = *b.get(start)?;
    let content_end = if first == b'\\' {
        closing_quote(b, start, b'\'')
    } else {
        start + utf8_len(first)
    };
    (b.get(content_end) == Some(&b'\'')).then_some(Span {
        content: start..content_end,
        end: content_end + 1,
    })
}

/// The offset of the next unescaped `quote` at or after `start`, or the end of the input.
fn closing_quote(b: &[u8], start: usize, quote: u8) -> usize {
    let mut j = start;
    while j < b.len() && b[j] != quote {
        j += if b[j] == b'\\' { 2 } else { 1 };
    }
    j.min(b.len())
}

/// Skips a `b` or `c` literal prefix.
fn skip_prefix(b: &[u8], i: usize) -> usize {
    if matches!(b.get(i), Some(b'b' | b'c')) {
        i + 1
    } else {
        i
    }
}

/// The byte length of the UTF-8 character starting with `first`.
fn utf8_len(first: u8) -> usize {
    match first.leading_ones() {
        0 => 1,
        n => n as usize,
    }
}

/// Whether `c` can be part of an identifier.
fn is_ident(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

#[cfg(test)]
mod tests {
    use super::mask;

    #[test]
    fn blanks_string_contents() {
        let masked = mask(r#"let s = "unsafe { x }"; unsafe { y }"#);
        assert_eq!(masked.matches("unsafe").count(), 1);
    }

    #[test]
    fn blanks_raw_strings_with_hashes() {
        let masked = mask(r##"re(r#"#\[path\s*="#); mod x;"##);
        assert!(!masked.contains("path"));
        assert!(masked.contains("mod x;"));
    }

    #[test]
    fn blanks_comments_including_nested_blocks() {
        let masked = mask("// unsafe {\n/* a /* unsafe { */ b */ fn f() {}");
        assert!(!masked.contains("unsafe"));
        assert!(masked.contains("fn f() {}"));
    }

    #[test]
    fn keeps_escaped_quotes_inside_strings() {
        let masked = mask(r#"let s = "a \" unsafe {"; unsafe {}"#);
        assert_eq!(masked.matches("unsafe").count(), 1);
    }

    #[test]
    fn char_quote_does_not_start_a_string() {
        let masked = mask(r#"let q = '"'; unsafe {}"#);
        assert!(masked.contains("unsafe {}"));
    }

    #[test]
    fn keeps_lifetimes() {
        let src = "fn f<'a>(x: &'a str) { unsafe {} }";
        assert_eq!(mask(src), src);
    }

    #[test]
    fn keeps_length_and_line_breaks() {
        let src = "let s = \"one\ntwo\"; // note\nlet b = b'x';";
        let masked = mask(src);
        assert_eq!(masked.len(), src.len());
        assert_eq!(masked.lines().count(), src.lines().count());
    }

    #[test]
    fn keeps_attribute_reason_keyword() {
        let masked = mask(r#"#[expect(clippy::x, reason = "because")]"#);
        assert!(masked.contains("reason = \""));
    }
}
