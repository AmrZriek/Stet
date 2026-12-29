//! Fail-closed `CF_HTML` / HTML in-place text-node patcher.
//!
//! Preserves rich formatting (bold, italics, underline, paragraph indentation,
//! fonts, links, Google Docs `docs-internal-guid` wrappers, Word `MsoNormal`
//! styles) when replacing corrected text in rich-text editors by patching ONLY
//! the changed text spans inside existing HTML text nodes.
//!
//! Safety invariants:
//! - Never parses or rewrites HTML via regex or heuristic tag stripping.
//! - Every non-whitespace character in `original` must align 1-to-1 with decoded
//!   HTML text nodes, and every line/paragraph break must align with HTML block
//!   boundaries, `<br>`, or preserved-whitespace newlines.
//! - Structural edits (added/removed line breaks, emptied paragraphs, edits
//!   crossing block boundaries or tables) fail closed (`None`) so the caller
//!   cleanly falls back to plain `CF_UNICODETEXT`.
//! - After patching, the patched fragment is re-tokenized and strictly
//!   re-aligned against `corrected`; any mismatch fails closed (`None`).

use stet_v2_wire::logical_chars;

/// Maximum `HTML Format` payload size captured and patched (2 MiB).
pub const MAX_RICH_HTML_BYTES: usize = 2 * 1024 * 1024;

/// Parsed Windows `CF_HTML` (`HTML Format`) envelope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CfHtml<'a> {
    pub html_doc: &'a str,
    pub frag_start_in_doc: usize,
    pub frag_end_in_doc: usize,
    pub source_url: Option<&'a str>,
}

impl<'a> CfHtml<'a> {
    pub fn fragment(&self) -> &'a str {
        &self.html_doc[self.frag_start_in_doc..self.frag_end_in_doc]
    }
}

/// Parse a Windows `CF_HTML` (`HTML Format`) byte slice into validated UTF-8
/// document and fragment slices. Returns `None` on malformed headers, invalid
/// UTF-8, or out-of-bounds / non-char-boundary offsets.
pub fn parse_cf_html(raw: &[u8]) -> Option<CfHtml<'_>> {
    if raw.is_empty() || raw.len() > MAX_RICH_HTML_BYTES {
        return None;
    }
    let trimmed = trim_trailing_nuls(raw);
    let text = std::str::from_utf8(trimmed).ok()?;

    let mut start_html: Option<usize> = None;
    let mut end_html: Option<usize> = None;
    let mut start_fragment: Option<usize> = None;
    let mut end_fragment: Option<usize> = None;
    let mut source_url: Option<&str> = None;

    let mut pos = 0usize;
    while pos < text.len() {
        let rest = &text[pos..];
        let line_end_rel = rest.find('\n').map_or(rest.len(), |i| i + 1);
        let line = rest[..line_end_rel].trim_end_matches(['\r', '\n']);
        if line.is_empty() || line.starts_with('<') {
            break;
        }
        let Some((key, val)) = line.split_once(':') else {
            break;
        };
        let key = key.trim();
        let val = val.trim();
        if key.eq_ignore_ascii_case("StartHTML") {
            start_html = val.parse::<usize>().ok();
        } else if key.eq_ignore_ascii_case("EndHTML") {
            end_html = val.parse::<usize>().ok();
        } else if key.eq_ignore_ascii_case("StartFragment") {
            start_fragment = val.parse::<usize>().ok();
        } else if key.eq_ignore_ascii_case("EndFragment") {
            end_fragment = val.parse::<usize>().ok();
        } else if key.eq_ignore_ascii_case("SourceURL") && !val.is_empty() {
            source_url = Some(val);
        }
        pos += line_end_rel;
        if let Some(sh) = start_html
            && pos >= sh
        {
            break;
        }
    }

    let sh = start_html?;
    let eh = end_html?;
    let sf = start_fragment?;
    let ef = end_fragment?;

    // Some writers count trailing NULs or omit trailing CRLF in EndHTML; reject
    // anything past the valid UTF-8 text or misordered.
    if sh > sf || sf > ef || ef > eh || eh > text.len() {
        return None;
    }
    if !text.is_char_boundary(sh)
        || !text.is_char_boundary(eh)
        || !text.is_char_boundary(sf)
        || !text.is_char_boundary(ef)
    {
        return None;
    }

    Some(CfHtml {
        html_doc: &text[sh..eh],
        frag_start_in_doc: sf - sh,
        frag_end_in_doc: ef - sh,
        source_url,
    })
}

/// Repack an HTML document and fragment range into a valid Windows `CF_HTML`
/// payload with exact 10-digit UTF-8 byte offsets and trailing NUL byte.
pub fn pack_cf_html(
    html_doc: &str,
    frag_start_in_doc: usize,
    frag_end_in_doc: usize,
    source_url: Option<&str>,
) -> Option<Vec<u8>> {
    if frag_start_in_doc > frag_end_in_doc
        || frag_end_in_doc > html_doc.len()
        || !html_doc.is_char_boundary(frag_start_in_doc)
        || !html_doc.is_char_boundary(frag_end_in_doc)
    {
        return None;
    }

    let clean_url = source_url
        .filter(|u| !u.is_empty() && !u.bytes().any(|b| b == b'\r' || b == b'\n' || b == 0));

    // Fixed-width 10-digit offsets guarantee deterministic header length:
    // "Version:0.9\r\n" (13)
    // "StartHTML:0000000000\r\n" (22)
    // "EndHTML:0000000000\r\n" (20)
    // "StartFragment:0000000000\r\n" (26)
    // "EndFragment:0000000000\r\n" (24)
    // = 105 bytes (+ optional "SourceURL:<url>\r\n").
    let mut header_len = 13 + 22 + 20 + 26 + 24;
    if let Some(url) = clean_url {
        header_len += "SourceURL:".len() + url.len() + 2;
    }

    let start_html = header_len;
    let end_html = header_len.checked_add(html_doc.len())?;
    let start_fragment = header_len.checked_add(frag_start_in_doc)?;
    let end_fragment = header_len.checked_add(frag_end_in_doc)?;

    if end_html > 9_999_999_999 || end_html.checked_add(1)? > MAX_RICH_HTML_BYTES {
        return None;
    }

    let mut out = String::with_capacity(end_html + 1);
    use std::fmt::Write;
    let _ = write!(
        out,
        "Version:0.9\r\nStartHTML:{start_html:010}\r\nEndHTML:{end_html:010}\r\nStartFragment:{start_fragment:010}\r\nEndFragment:{end_fragment:010}\r\n"
    );
    if let Some(url) = clean_url {
        let _ = write!(out, "SourceURL:{url}\r\n");
    }
    debug_assert_eq!(out.len(), header_len);
    out.push_str(html_doc);

    let mut bytes = out.into_bytes();
    bytes.push(0);
    Some(bytes)
}

/// Patch a Windows `CF_HTML` (`HTML Format`) payload so its text changes from
/// `original` to `corrected` while preserving all inline and block formatting.
///
/// Returns `None` (fail closed) on any header error, HTML syntax anomaly,
/// alignment mismatch, structural paragraph/line change, or post-patch
/// verification mismatch.
pub fn patch_cf_html(raw_cf_html: &[u8], original: &str, corrected: &str) -> Option<Vec<u8>> {
    let parsed = parse_cf_html(raw_cf_html)?;
    let patched_fragment = patch_html_fragment(parsed.fragment(), original, corrected)?;

    let mut new_doc = String::with_capacity(
        parsed.html_doc.len() - parsed.fragment().len() + patched_fragment.len(),
    );
    new_doc.push_str(&parsed.html_doc[..parsed.frag_start_in_doc]);
    let new_frag_start = new_doc.len();
    new_doc.push_str(&patched_fragment);
    let new_frag_end = new_doc.len();
    new_doc.push_str(&parsed.html_doc[parsed.frag_end_in_doc..]);

    // Strip editor-private clipboard identities so the editor imports our
    // patched HTML instead of re-inserting its cached (uncorrected) copy.
    let (new_doc, removed) = strip_editor_clipboard_ids(&new_doc, new_frag_start, new_frag_end);
    let new_frag_end = new_frag_end - removed.1;
    let new_frag_start = new_frag_start - removed.0;
    let patched_fragment = &new_doc[new_frag_start..new_frag_end];
    let verify_tokens = tokenize_fragment(patched_fragment)?;
    let verify_stream = build_html_stream(patched_fragment, &verify_tokens);
    let corr_chars: Vec<char> = logical_chars(corrected).collect();
    align_stream_to_text(&verify_stream, &corr_chars)?;

    let packed = pack_cf_html(&new_doc, new_frag_start, new_frag_end, parsed.source_url)?;
    // Final round-trip sanity check on the serialized CF_HTML header/offsets.
    let reparsed = parse_cf_html(&packed)?;
    if reparsed.fragment() != patched_fragment {
        return None;
    }
    Some(packed)
}

/// Patch a standalone UTF-8 HTML document (e.g. macOS `public.html`) in place.
/// Preserves `<html>`, `<head>`, `<style>`, and wrapper markers while patching
/// only the prose text nodes inside the fragment or `<body>`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn patch_html_document(raw_html: &str, original: &str, corrected: &str) -> Option<String> {
    if raw_html.is_empty() || raw_html.len() > MAX_RICH_HTML_BYTES {
        return None;
    }
    let (frag_start, frag_end) = locate_document_fragment(raw_html);
    let patched = patch_html_fragment(&raw_html[frag_start..frag_end], original, corrected)?;
    let mut out = String::with_capacity(raw_html.len() - (frag_end - frag_start) + patched.len());
    out.push_str(&raw_html[..frag_start]);
    out.push_str(&patched);
    out.push_str(&raw_html[frag_end..]);
    let (out, _) = strip_editor_clipboard_ids(&out, 0, 0);
    if out.len() > MAX_RICH_HTML_BYTES {
        return None;
    }
    Some(out)
}

/// Attribute prefixes that make an editor substitute its own internal clipboard
/// cache for the HTML on the clipboard. Google Docs/Slides tag every copy with
/// `id="docs-internal-guid-…"`; when a paste carries the guid of Docs' last
/// copy, Docs re-inserts that cached slice (the *original*, uncorrected text)
/// and ignores our patched HTML entirely. Removing the id forces a normal HTML
/// import that still honours every inline style.
const EDITOR_CLIPBOARD_ID_PREFIXES: [&str; 2] =
    ["id=\"docs-internal-guid-", "id='docs-internal-guid-"];

/// Remove editor-private clipboard id attributes from `html`.
///
/// Returns the cleaned document plus how many bytes were removed before
/// `frag_start` and before `frag_end` (so callers can shift fragment offsets).
fn strip_editor_clipboard_ids(
    html: &str,
    frag_start: usize,
    frag_end: usize,
) -> (String, (usize, usize)) {
    let mut out = String::with_capacity(html.len());
    let mut removed_before_start = 0usize;
    let mut removed_before_end = 0usize;
    let mut cursor = 0usize;
    loop {
        let next = EDITOR_CLIPBOARD_ID_PREFIXES
            .iter()
            .filter_map(|p| html[cursor..].find(p).map(|i| (cursor + i, *p)))
            .min_by_key(|(i, _)| *i);
        let Some((at, prefix)) = next else { break };
        let quote = prefix.as_bytes()[prefix.len() - "docs-internal-guid-".len() - 1];
        let value_start = at + prefix.len();
        let Some(close_rel) = html.as_bytes()[value_start..]
            .iter()
            .position(|b| *b == quote)
        else {
            break;
        };
        // Only strip a real attribute: it must follow ASCII whitespace inside a tag.
        let inside_tag = match (html[..at].rfind('<'), html[..at].rfind('>')) {
            (Some(lt), Some(gt)) => lt > gt,
            (Some(_), None) => true,
            _ => false,
        };
        let ws_start = html[..at]
            .bytes()
            .rev()
            .take_while(u8::is_ascii_whitespace)
            .count();
        if ws_start == 0 || !inside_tag {
            out.push_str(&html[cursor..value_start]);
            cursor = value_start;
            continue;
        }
        let cut_start = at - ws_start;
        let cut_end = value_start + close_rel + 1;
        let straddles = |b: usize| cut_start < b && b < cut_end;
        if straddles(frag_start) || straddles(frag_end) {
            out.push_str(&html[cursor..cut_end]);
            cursor = cut_end;
            continue;
        }
        out.push_str(&html[cursor..cut_start]);
        let cut_len = cut_end - cut_start;
        if cut_end <= frag_start {
            removed_before_start += cut_len;
        }
        if cut_end <= frag_end {
            removed_before_end += cut_len;
        }
        cursor = cut_end;
    }
    out.push_str(&html[cursor..]);
    (out, (removed_before_start, removed_before_end))
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn locate_document_fragment(html: &str) -> (usize, usize) {
    const START_MARK: &str = "<!--StartFragment-->";
    const END_MARK: &str = "<!--EndFragment-->";
    if let Some(s) = html.find(START_MARK) {
        let after = s + START_MARK.len();
        if let Some(e_rel) = html[after..].find(END_MARK) {
            return (after, after + e_rel);
        }
    }
    (0, html.len())
}

/// Patch an HTML fragment in place so its plain text transitions from
/// `original` to `corrected`, returning `None` if alignment or post-patch
/// verification does not strictly succeed.
pub fn patch_html_fragment(fragment: &str, original: &str, corrected: &str) -> Option<String> {
    if fragment.is_empty() || fragment.len() > MAX_RICH_HTML_BYTES {
        return None;
    }
    let orig_chars: Vec<char> = logical_chars(original).collect();
    let corr_chars: Vec<char> = logical_chars(corrected).collect();

    if !orig_chars.iter().any(|c| !is_plain_ws(*c)) || !corr_chars.iter().any(|c| !is_plain_ws(*c))
    {
        return None;
    }

    // Structural invariant: line/paragraph break count must match so we never
    // silently split or merge HTML block elements.
    let orig_nl = orig_chars.iter().filter(|&&c| c == '\n').count();
    let corr_nl = corr_chars.iter().filter(|&&c| c == '\n').count();
    if orig_nl != corr_nl {
        return None;
    }

    let tokens = tokenize_fragment(fragment)?;
    let stream = build_html_stream(fragment, &tokens);
    let mapped = align_stream_to_text(&stream, &orig_chars)?;
    debug_assert_eq!(mapped.len(), orig_chars.len());

    let orig_lines = split_line_ranges(&orig_chars);
    let corr_lines = split_line_ranges(&corr_chars);
    if orig_lines.len() != corr_lines.len() {
        return None;
    }

    let mut patches: Vec<BytePatch> = Vec::new();
    for (orig_range, corr_range) in orig_lines.into_iter().zip(corr_lines) {
        let orig_slice = &orig_chars[orig_range.0..orig_range.1];
        let corr_slice = &corr_chars[corr_range.0..corr_range.1];
        if orig_slice == corr_slice {
            continue;
        }
        // Refuse turning a non-empty paragraph into an empty one (or vice versa):
        // empty `<p></p>` blocks distort layout in rich editors.
        let orig_has_text = orig_slice.iter().any(|c| !is_plain_ws(*c));
        let corr_has_text = corr_slice.iter().any(|c| !is_plain_ws(*c));
        if orig_has_text != corr_has_text {
            return None;
        }
        let ops = diff_line(orig_slice, corr_slice);
        collect_line_patches(
            orig_range.0,
            orig_range.1,
            corr_range.0,
            &orig_chars,
            &corr_chars,
            &mapped,
            &ops,
            &mut patches,
        )?;
    }

    let patched = apply_byte_patches(fragment, patches)?;
    if patched.len() > MAX_RICH_HTML_BYTES {
        return None;
    }

    // Post-patch invariant check: re-tokenize and strictly align against `corrected`.
    let verify_tokens = tokenize_fragment(&patched)?;
    let verify_stream = build_html_stream(&patched, &verify_tokens);
    let _verified = align_stream_to_text(&verify_stream, &corr_chars)?;

    Some(patched)
}

fn trim_trailing_nuls(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1] == 0 {
        end -= 1;
    }
    &bytes[..end]
}

fn is_plain_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{00a0}' | '\u{000c}')
}

fn is_inline_plain_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\u{00a0}')
}

fn is_html_ascii_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{000c}')
}

// ============================================================================
// Stage 2: HTML Fragment Tokenizer
// ============================================================================

#[derive(Debug, Clone)]
enum Token {
    Comment,
    SkipBlock,
    Tag {
        name_lower: String,
        is_closing: bool,
        is_self_closing: bool,
        raw_start: usize,
        raw_end: usize,
    },
    Text {
        raw_start: usize,
        raw_end: usize,
    },
}

fn tokenize_fragment(fragment: &str) -> Option<Vec<Token>> {
    let bytes = fragment.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::new();
    let mut pos = 0usize;

    while pos < len {
        if bytes[pos] != b'<' {
            let start = pos;
            while pos < len && bytes[pos] != b'<' {
                pos += 1;
            }
            tokens.push(Token::Text {
                raw_start: start,
                raw_end: pos,
            });
            continue;
        }

        // Comment: <!-- ... -->
        if fragment[pos..].starts_with("<!--") {
            let after_open = pos + 4;
            let close_rel = fragment[after_open..].find("-->")?;
            pos = after_open + close_rel + 3;
            tokens.push(Token::Comment);
            continue;
        }

        // Declaration / CDATA / processing instruction: <! ... > or <? ... >
        if pos + 1 < len && (bytes[pos + 1] == b'!' || bytes[pos + 1] == b'?') {
            let close_rel = find_tag_end(fragment, pos + 2)?;
            pos = pos + 2 + close_rel + 1;
            tokens.push(Token::Comment);
            continue;
        }

        // Opening or closing tag.
        let tag_start = pos;
        let mut cursor = pos + 1;
        let is_closing = if cursor < len && bytes[cursor] == b'/' {
            cursor += 1;
            true
        } else {
            false
        };

        let name_start = cursor;
        if cursor >= len || !bytes[cursor].is_ascii_alphabetic() {
            // Unescaped '<' in HTML source is malformed for our fail-closed parser.
            return None;
        }
        while cursor < len
            && (bytes[cursor].is_ascii_alphanumeric()
                || matches!(bytes[cursor], b'-' | b'_' | b':'))
        {
            cursor += 1;
        }
        let name_lower = fragment[name_start..cursor].to_ascii_lowercase();

        let close_rel = find_tag_end(fragment, cursor)?;
        let tag_end = cursor + close_rel + 1;

        // Check for trailing '/' before '>' (excluding quoted attributes).
        let before_gt = fragment[cursor..tag_end - 1].trim_end();
        let is_self_closing = !is_closing && before_gt.ends_with('/');

        pos = tag_end;

        if !is_closing && !is_self_closing && is_skip_block_tag(&name_lower) {
            let close_end = find_closing_skip_block(fragment, pos, &name_lower)?;
            pos = close_end;
            tokens.push(Token::SkipBlock);
            continue;
        }

        tokens.push(Token::Tag {
            name_lower,
            is_closing,
            is_self_closing,
            raw_start: tag_start,
            raw_end: tag_end,
        });
    }

    Some(tokens)
}

/// Find the closing `>` of a tag starting at `from`, skipping single- or
/// double-quoted attribute values.
fn find_tag_end(s: &str, from: usize) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = from;
    let mut quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        match quote {
            Some(q) => {
                if b == q {
                    quote = None;
                }
            }
            None => match b {
                b'"' | b'\'' => quote = Some(b),
                b'>' => return Some(i - from),
                _ => {}
            },
        }
        i += 1;
    }
    None
}

fn find_closing_skip_block(s: &str, from: usize, tag_lower: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let mut i = from;
    while i < bytes.len() {
        if bytes[i] == b'<' && i + 2 < bytes.len() && bytes[i + 1] == b'/' {
            let name_start = i + 2;
            let name_end = name_start + tag_lower.len();
            if name_end <= bytes.len()
                && s.is_char_boundary(name_start)
                && s.is_char_boundary(name_end)
                && s[name_start..name_end].eq_ignore_ascii_case(tag_lower)
            {
                let mut j = name_end;
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'>' {
                    return Some(j + 1);
                }
            }
        }
        i += 1;
    }
    None
}

fn is_skip_block_tag(name: &str) -> bool {
    matches!(
        name,
        "style" | "script" | "head" | "title" | "noscript" | "template" | "svg" | "math"
    )
}

fn is_void_tag(name: &str) -> bool {
    matches!(
        name,
        "area"
            | "base"
            | "br"
            | "col"
            | "embed"
            | "hr"
            | "img"
            | "input"
            | "link"
            | "meta"
            | "param"
            | "source"
            | "track"
            | "wbr"
    )
}

fn is_block_tag(name: &str) -> bool {
    matches!(
        name,
        "address"
            | "article"
            | "aside"
            | "blockquote"
            | "caption"
            | "dd"
            | "details"
            | "dialog"
            | "div"
            | "dl"
            | "dt"
            | "fieldset"
            | "figcaption"
            | "figure"
            | "footer"
            | "form"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "header"
            | "hgroup"
            | "hr"
            | "li"
            | "main"
            | "nav"
            | "ol"
            | "p"
            | "pre"
            | "section"
            | "table"
            | "tbody"
            | "tfoot"
            | "thead"
            | "tr"
            | "ul"
    )
}

fn is_cell_tag(name: &str) -> bool {
    matches!(name, "td" | "th")
}

/// Inspect a tag's raw HTML for `white-space` CSS declarations inside `style="..."`.
fn detect_style_preserve_ws(raw_tag: &str) -> Option<bool> {
    let lower = raw_tag.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let mut search_from = 0usize;
    let style_val = loop {
        let rel = lower[search_from..].find("style")?;
        let pos = search_from + rel;
        search_from = pos + 5;
        // Must be a standalone attribute name preceded by ASCII whitespace.
        if pos == 0 || !bytes[pos - 1].is_ascii_whitespace() {
            continue;
        }
        let after = lower[pos + 5..].trim_start();
        let Some(after_eq) = after.strip_prefix('=') else {
            continue;
        };
        let after_eq = after_eq.trim_start();
        let Some(&quote) = after_eq.as_bytes().first() else {
            continue;
        };
        if quote != b'"' && quote != b'\'' {
            continue;
        }
        let inner = &after_eq[1..];
        let end = inner.find(quote as char)?;
        break &inner[..end];
    };

    let mut result = None;
    for decl in style_val.split(';') {
        if let Some((prop, val)) = decl.split_once(':')
            && prop.trim() == "white-space"
        {
            let v = val.split_whitespace().next().unwrap_or("");
            match v {
                "pre" | "pre-wrap" | "break-spaces" => result = Some(true),
                "normal" | "nowrap" | "pre-line" => result = Some(false),
                _ => {}
            }
        }
    }
    result
}

// ============================================================================
// Stage 3: HTML Stream & Entity Decoder with Exact Raw Byte Offsets
// ============================================================================

#[derive(Debug, Clone, Copy)]
struct HtmlChar {
    ch: char,
    raw_start: usize,
    raw_end: usize,
    text_node_idx: usize,
    preserve_ws: bool,
}

#[derive(Debug, Clone, Copy)]
enum StreamItem {
    Char(HtmlChar),
    BlockBoundary { is_close: bool },
    ExplicitBr,
    CellBoundary,
}

fn build_html_stream(fragment: &str, tokens: &[Token]) -> Vec<StreamItem> {
    let mut items = Vec::new();
    let mut ws_stack: Vec<(String, bool)> = Vec::new();
    let mut current_preserve_ws = false;
    let mut text_node_idx = 0usize;

    for token in tokens {
        match token {
            Token::Comment | Token::SkipBlock => {}
            Token::Tag {
                name_lower,
                is_closing,
                is_self_closing,
                raw_start,
                raw_end,
            } => {
                if name_lower == "br" && !*is_closing {
                    items.push(StreamItem::ExplicitBr);
                    continue;
                }
                if is_cell_tag(name_lower) {
                    items.push(StreamItem::CellBoundary);
                } else if is_block_tag(name_lower) {
                    items.push(StreamItem::BlockBoundary {
                        is_close: *is_closing,
                    });
                }

                if *is_closing {
                    if let Some(idx) = ws_stack.iter().rposition(|(n, _)| n == name_lower) {
                        current_preserve_ws = ws_stack[idx].1;
                        ws_stack.truncate(idx);
                    }
                } else if !*is_self_closing && !is_void_tag(name_lower) {
                    let prev_ws = current_preserve_ws;
                    if name_lower == "pre" {
                        current_preserve_ws = true;
                    } else if let Some(override_ws) =
                        detect_style_preserve_ws(&fragment[*raw_start..*raw_end])
                    {
                        current_preserve_ws = override_ws;
                    }
                    ws_stack.push((name_lower.clone(), prev_ws));
                }
            }
            Token::Text { raw_start, raw_end } => {
                let idx = text_node_idx;
                text_node_idx += 1;
                decode_text_node(
                    fragment,
                    *raw_start,
                    *raw_end,
                    idx,
                    current_preserve_ws,
                    &mut items,
                );
            }
        }
    }

    items
}

fn decode_text_node(
    fragment: &str,
    raw_start: usize,
    raw_end: usize,
    text_node_idx: usize,
    preserve_ws: bool,
    out: &mut Vec<StreamItem>,
) {
    let slice = &fragment[raw_start..raw_end];
    let bytes = slice.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let abs_start = raw_start + i;
        if bytes[i] == b'&'
            && let Some((decoded, consumed)) = decode_entity(&slice[i..])
        {
            out.push(StreamItem::Char(HtmlChar {
                ch: decoded,
                raw_start: abs_start,
                raw_end: abs_start + consumed,
                text_node_idx,
                preserve_ws,
            }));
            i += consumed;
            continue;
        }
        if preserve_ws && bytes[i] == b'\r' {
            let consumed = if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                2
            } else {
                1
            };
            out.push(StreamItem::Char(HtmlChar {
                ch: '\n',
                raw_start: abs_start,
                raw_end: abs_start + consumed,
                text_node_idx,
                preserve_ws,
            }));
            i += consumed;
            continue;
        }
        let ch = slice[i..].chars().next().unwrap();
        let ch_len = ch.len_utf8();
        out.push(StreamItem::Char(HtmlChar {
            ch,
            raw_start: abs_start,
            raw_end: abs_start + ch_len,
            text_node_idx,
            preserve_ws,
        }));
        i += ch_len;
    }
}

fn decode_entity(s: &str) -> Option<(char, usize)> {
    debug_assert!(s.starts_with('&'));
    let semi = s[1..].find(';')?;
    if semi == 0 || semi > 32 {
        return None;
    }
    let body = &s[1..1 + semi];
    let total = semi + 2;

    if let Some(num) = body.strip_prefix('#') {
        let cp = if let Some(hex) = num.strip_prefix('x').or_else(|| num.strip_prefix('X')) {
            if hex.is_empty() || hex.len() > 6 {
                return None;
            }
            u32::from_str_radix(hex, 16).ok()?
        } else {
            if num.is_empty() || num.len() > 7 {
                return None;
            }
            num.parse::<u32>().ok()?
        };
        if cp == 0 {
            return None;
        }
        let ch = char::from_u32(cp)?;
        return Some((ch, total));
    }

    let ch = match body {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{00a0}',
        "ensp" => '\u{2002}',
        "emsp" => '\u{2003}',
        "thinsp" => '\u{2009}',
        "ndash" => '\u{2013}',
        "mdash" => '\u{2014}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "sbquo" => '\u{201a}',
        "ldquo" => '\u{201c}',
        "rdquo" => '\u{201d}',
        "bdquo" => '\u{201e}',
        "hellip" => '\u{2026}',
        "bull" => '\u{2022}',
        "middot" => '\u{00b7}',
        "copy" => '\u{00a9}',
        "reg" => '\u{00ae}',
        "trade" => '\u{2122}',
        "sect" => '\u{00a7}',
        "para" => '\u{00b6}',
        "deg" => '\u{00b0}',
        "plusmn" => '\u{00b1}',
        "times" => '\u{00d7}',
        "divide" => '\u{00f7}',
        "minus" => '\u{2212}',
        "euro" => '\u{20ac}',
        "pound" => '\u{00a3}',
        "yen" => '\u{00a5}',
        "cent" => '\u{00a2}',
        "laquo" => '\u{00ab}',
        "raquo" => '\u{00bb}',
        "lsaquo" => '\u{2039}',
        "rsaquo" => '\u{203a}',
        "frac12" => '\u{00bd}',
        "frac14" => '\u{00bc}',
        "frac34" => '\u{00be}',
        "shy" => '\u{00ad}',
        "zwnj" => '\u{200c}',
        "zwj" => '\u{200d}',
        "lrm" => '\u{200e}',
        "rlm" => '\u{200f}',
        "iexcl" => '\u{00a1}',
        "iquest" => '\u{00bf}',
        "not" => '\u{00ac}',
        "micro" => '\u{00b5}',
        "sup1" => '\u{00b9}',
        "sup2" => '\u{00b2}',
        "sup3" => '\u{00b3}',
        "le" => '\u{2264}',
        "ge" => '\u{2265}',
        "ne" => '\u{2260}',
        "infin" => '\u{221e}',
        "larr" => '\u{2190}',
        "uarr" => '\u{2191}',
        "rarr" => '\u{2192}',
        "darr" => '\u{2193}',
        "harr" => '\u{2194}',
        "aacute" => '\u{00e1}',
        "Aacute" => '\u{00c1}',
        "agrave" => '\u{00e0}',
        "Agrave" => '\u{00c0}',
        "acirc" => '\u{00e2}',
        "auml" => '\u{00e4}',
        "Auml" => '\u{00c4}',
        "eacute" => '\u{00e9}',
        "Eacute" => '\u{00c9}',
        "egrave" => '\u{00e8}',
        "Egrave" => '\u{00c8}',
        "ecirc" => '\u{00ea}',
        "euml" => '\u{00eb}',
        "iacute" => '\u{00ed}',
        "igrave" => '\u{00ec}',
        "icirc" => '\u{00ee}',
        "iuml" => '\u{00ef}',
        "ntilde" => '\u{00f1}',
        "Ntilde" => '\u{00d1}',
        "oacute" => '\u{00f3}',
        "ograve" => '\u{00f2}',
        "ocirc" => '\u{00f4}',
        "ouml" => '\u{00f6}',
        "Ouml" => '\u{00d6}',
        "uacute" => '\u{00fa}',
        "ugrave" => '\u{00f9}',
        "ucirc" => '\u{00fb}',
        "uuml" => '\u{00fc}',
        "Uuml" => '\u{00dc}',
        "ccedil" => '\u{00e7}',
        "Ccedil" => '\u{00c7}',
        "szlig" => '\u{00df}',
        _ => return None,
    };
    Some((ch, total))
}

fn escape_html_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            other => out.push(other),
        }
    }
    out
}

// ============================================================================
// Stage 4: Strict Alignment of HTML Stream to Plain Text
// ============================================================================

#[derive(Debug, Clone)]
struct TextAnchor {
    /// One or more raw byte ranges in `fragment` owned by this character
    /// (typically 1 range; >1 only for collapsed multi-node whitespace).
    spans: Vec<(usize, usize)>,
    text_node_idx: usize,
}

impl TextAnchor {
    fn single(hc: HtmlChar) -> Self {
        Self {
            spans: vec![(hc.raw_start, hc.raw_end)],
            text_node_idx: hc.text_node_idx,
        }
    }
    fn first_start(&self) -> usize {
        self.spans[0].0
    }
    fn last_end(&self) -> usize {
        self.spans[self.spans.len() - 1].1
    }
}

#[derive(Debug, Clone)]
enum MappedChar {
    Text(TextAnchor),
    StructuralBreak,
    StructuralTab,
}

/// Align `stream` strictly against `text` (logical `\n` chars).
/// Returns one `MappedChar` per element of `text`, or `None` on any mismatch.
fn align_stream_to_text(stream: &[StreamItem], text: &[char]) -> Option<Vec<MappedChar>> {
    // Collect indices of all non-whitespace chars in `text` (ignoring BOM \u{feff}).
    let text_non_ws: Vec<usize> = text
        .iter()
        .enumerate()
        .filter(|(_, c)| !is_plain_ws(**c) && **c != '\u{feff}')
        .map(|(i, _)| i)
        .collect();

    // Collect indices of all non-whitespace HtmlChars in `stream` (ignoring BOM \u{feff}).
    let stream_non_ws: Vec<usize> = stream
        .iter()
        .enumerate()
        .filter_map(|(i, item)| match item {
            StreamItem::Char(hc) if !is_plain_ws(hc.ch) && hc.ch != '\u{feff}' => Some(i),
            _ => None,
        })
        .collect();

    if text_non_ws.is_empty() || text_non_ws.len() != stream_non_ws.len() {
        return None;
    }

    let mut mapped: Vec<Option<MappedChar>> = vec![None; text.len()];

    // Verify every visible non-whitespace character matches 1-to-1 in exact order.
    for (&ti, &si) in text_non_ws.iter().zip(stream_non_ws.iter()) {
        let StreamItem::Char(hc) = stream[si] else {
            return None;
        };
        if text[ti] != hc.ch {
            return None;
        }
        mapped[ti] = Some(MappedChar::Text(TextAnchor::single(hc)));
    }

    // Align leading gap before first non-whitespace char.
    let first_ti = text_non_ws[0];
    let first_si = stream_non_ws[0];
    align_edge_gap(
        &text[..first_ti],
        &stream[..first_si],
        true,
        &mut mapped[..first_ti],
    )?;

    // Align every internal gap between consecutive non-whitespace chars.
    for pair in 0..text_non_ws.len() - 1 {
        let t_start = text_non_ws[pair] + 1;
        let t_end = text_non_ws[pair + 1];
        let s_start = stream_non_ws[pair] + 1;
        let s_end = stream_non_ws[pair + 1];
        align_internal_gap(
            &text[t_start..t_end],
            &stream[s_start..s_end],
            &mut mapped[t_start..t_end],
        )?;
    }

    // Align trailing gap after last non-whitespace char.
    let last_ti = *text_non_ws.last().unwrap();
    let last_si = *stream_non_ws.last().unwrap();
    align_edge_gap(
        &text[last_ti + 1..],
        &stream[last_si + 1..],
        false,
        &mut mapped[last_ti + 1..],
    )?;

    // Every character in `text` must now be mapped (BOMs if any are mapped as StructuralBreak
    // only if unhandled; wait: fail closed if any unmapped char remains).
    mapped.into_iter().collect()
}

fn align_edge_gap(
    text_gap: &[char],
    html_gap: &[StreamItem],
    is_leading: bool,
    out: &mut [Option<MappedChar>],
) -> Option<()> {
    if text_gap.is_empty() {
        // Leading/trailing block tags, comments, or trailing Apple-interchange <br>
        // are allowed when plain text has no leading/trailing whitespace.
        // Only reject if there is preserved visible whitespace with no counterpart?
        // Actually in Google Docs/Word, trailing spaces inside spans ARE in plain text,
        // whereas inter-tag collapsible whitespace is not.
        if html_gap.iter().any(|item| match item {
            StreamItem::Char(hc) => hc.preserve_ws && hc.ch != '\u{feff}',
            _ => false,
        }) {
            return None;
        }
        return Some(());
    }

    let has_nl = text_gap.contains(&'\n');
    if !has_nl {
        // Pure inline whitespace at start or end of selection.
        let relevant_html = if is_leading {
            // Take HtmlChars after the last BlockBoundary/ExplicitBr.
            let after = html_gap
                .iter()
                .rposition(|it| {
                    matches!(
                        it,
                        StreamItem::BlockBoundary { .. } | StreamItem::ExplicitBr
                    )
                })
                .map_or(0, |p| p + 1);
            &html_gap[after..]
        } else {
            // Take HtmlChars before the first BlockBoundary/ExplicitBr.
            let before = html_gap
                .iter()
                .position(|it| {
                    matches!(
                        it,
                        StreamItem::BlockBoundary { .. } | StreamItem::ExplicitBr
                    )
                })
                .unwrap_or(html_gap.len());
            &html_gap[..before]
        };
        return match_inline_ws(text_gap, relevant_html, out);
    }

    // Contains '\n' at leading or trailing edge.
    if is_leading {
        // Leading newlines before first non-ws char require preserved literal newlines
        // or explicit <br> / closed empty block.
        if match_preserved_literal_gap(text_gap, html_gap, out) {
            return Some(());
        }
        let last_nl = text_gap.iter().rposition(|&c| c == '\n')?;
        let nl_part = &text_gap[..=last_nl];
        let inline_after = &text_gap[last_nl + 1..];

        let max_breaks = count_edge_break_capacity(html_gap, true);
        let nl_count = nl_part.iter().filter(|&&c| c == '\n').count();
        if nl_count == 0 || nl_count > max_breaks {
            return None;
        }
        for slot in &mut out[..=last_nl] {
            *slot = Some(MappedChar::StructuralBreak);
        }
        if !inline_after.is_empty() {
            let after_break = html_gap
                .iter()
                .rposition(|it| {
                    matches!(
                        it,
                        StreamItem::BlockBoundary { .. } | StreamItem::ExplicitBr
                    )
                })
                .map_or(0, |p| p + 1);
            match_inline_ws(
                inline_after,
                &html_gap[after_break..],
                &mut out[last_nl + 1..],
            )?;
        }
        Some(())
    } else {
        if match_preserved_literal_gap(text_gap, html_gap, out) {
            return Some(());
        }
        let first_nl = text_gap.iter().position(|&c| c == '\n')?;
        let inline_before = &text_gap[..first_nl];
        let nl_part = &text_gap[first_nl..];

        if !inline_before.is_empty() {
            let before_break = html_gap
                .iter()
                .position(|it| {
                    matches!(
                        it,
                        StreamItem::BlockBoundary { .. } | StreamItem::ExplicitBr
                    )
                })
                .unwrap_or(html_gap.len());
            match_inline_ws(
                inline_before,
                &html_gap[..before_break],
                &mut out[..first_nl],
            )?;
        }
        let max_breaks = count_edge_break_capacity(html_gap, false);
        let nl_count = nl_part.iter().filter(|&&c| c == '\n').count();
        if nl_count == 0 || nl_count > max_breaks {
            return None;
        }
        for slot in &mut out[first_nl..] {
            *slot = Some(MappedChar::StructuralBreak);
        }
        Some(())
    }
}

fn align_internal_gap(
    text_gap: &[char],
    html_gap: &[StreamItem],
    out: &mut [Option<MappedChar>],
) -> Option<()> {
    let has_nl = text_gap.contains(&'\n');
    let has_html_break = html_gap.iter().any(|it| {
        matches!(
            it,
            StreamItem::BlockBoundary { .. } | StreamItem::ExplicitBr
        )
    });

    if !has_nl {
        // If HTML has a block boundary or `<br>` between two non-whitespace runs,
        // plain text MUST contain a newline unless it's a pure cell separator (`\t`).
        if has_html_break {
            return None;
        }
        if text_gap.is_empty() {
            // No whitespace in plain text: reject if HTML had visible whitespace chars
            // between two inline runs (except BOM).
            let has_visible_ws = html_gap
                .iter()
                .any(|it| matches!(it, StreamItem::Char(hc) if hc.ch != '\u{feff}'));
            if has_visible_ws {
                return None;
            }
            return Some(());
        }
        return match_inline_ws(text_gap, html_gap, out);
    }

    // `text_gap` contains at least one '\n'.
    // 1. Check preserved-whitespace literal newlines (e.g. `<pre>` or soft `\n` in pre-wrap).
    if !has_html_break && match_preserved_literal_gap(text_gap, html_gap, out) {
        return Some(());
    }

    // 2. Otherwise require HTML structural break(s) (block tags or `<br>`).
    if !has_html_break {
        return None;
    }

    let first_nl = text_gap.iter().position(|&c| c == '\n')?;
    let last_nl = text_gap.iter().rposition(|&c| c == '\n')?;
    let before_nl = &text_gap[..first_nl];
    let nl_mid = &text_gap[first_nl..=last_nl];
    let after_nl = &text_gap[last_nl + 1..];

    let first_break_pos = html_gap.iter().position(|it| {
        matches!(
            it,
            StreamItem::BlockBoundary { .. } | StreamItem::ExplicitBr
        )
    })?;
    let last_break_pos = html_gap.iter().rposition(|it| {
        matches!(
            it,
            StreamItem::BlockBoundary { .. } | StreamItem::ExplicitBr
        )
    })?;

    if !before_nl.is_empty() {
        match_inline_ws(
            before_nl,
            &html_gap[..first_break_pos],
            &mut out[..first_nl],
        )?;
    }
    if !after_nl.is_empty() {
        match_inline_ws(
            after_nl,
            &html_gap[last_break_pos + 1..],
            &mut out[last_nl + 1..],
        )?;
    }

    let max_breaks = count_internal_break_capacity(html_gap);
    let nl_count = nl_mid.iter().filter(|&&c| c == '\n').count();
    if nl_count == 0 || nl_count > max_breaks {
        return None;
    }
    for slot in &mut out[first_nl..=last_nl] {
        *slot = Some(MappedChar::StructuralBreak);
    }
    Some(())
}

/// Match a gap verbatim against `preserve_ws` `HtmlChar`s (including `\n`).
fn match_preserved_literal_gap(
    text_gap: &[char],
    html_gap: &[StreamItem],
    out: &mut [Option<MappedChar>],
) -> bool {
    let chars: Vec<HtmlChar> = html_gap
        .iter()
        .filter_map(|it| match it {
            StreamItem::Char(hc) if hc.ch != '\u{feff}' => Some(*hc),
            _ => None,
        })
        .collect();
    if chars.len() != text_gap.len() {
        return false;
    }
    for ((&tc, &hc), slot) in text_gap.iter().zip(chars.iter()).zip(out.iter_mut()) {
        if !hc.preserve_ws && tc == '\n' {
            return false;
        }
        if !inline_ws_char_matches(tc, hc.ch, hc.preserve_ws) {
            return false;
        }
        *slot = Some(if tc == '\n' {
            MappedChar::StructuralBreak
        } else {
            MappedChar::Text(TextAnchor::single(hc))
        });
    }
    true
}

fn inline_ws_char_matches(plain: char, html: char, preserve_ws: bool) -> bool {
    match plain {
        ' ' | '\u{00a0}' => {
            html == ' ' || html == '\u{00a0}' || (!preserve_ws && is_html_ascii_ws(html))
        }
        '\t' => html == '\t',
        '\n' => html == '\n' && preserve_ws,
        '\u{feff}' => html == '\u{feff}',
        _ => false,
    }
}

/// Match a run of inline whitespace (`' '`, `'\t'`, `'\u{a0}'`) against HTML items.
fn match_inline_ws(
    text_ws: &[char],
    html_gap: &[StreamItem],
    out: &mut [Option<MappedChar>],
) -> Option<()> {
    // Filter BOMs out of text_ws? Keep strict length match with out.
    let html_chars: Vec<HtmlChar> = html_gap
        .iter()
        .filter_map(|it| match it {
            StreamItem::Char(hc) if hc.ch != '\u{feff}' => Some(*hc),
            _ => None,
        })
        .collect();

    // Case 1: Single tab across a table cell boundary (`</td><td>`).
    if text_ws == ['\t']
        && html_gap
            .iter()
            .any(|it| matches!(it, StreamItem::CellBoundary))
        && !html_chars.iter().any(|hc| hc.ch == '\t')
    {
        out[0] = Some(MappedChar::StructuralTab);
        return Some(());
    }

    // Case 2: Exact 1-to-1 match with HTML whitespace chars (handles Google Docs
    // `white-space: pre-wrap`, multiple spaces, `&nbsp;`, single spaces).
    if html_chars.len() == text_ws.len()
        && text_ws
            .iter()
            .zip(html_chars.iter())
            .all(|(&tc, &hc)| inline_ws_char_matches(tc, hc.ch, hc.preserve_ws))
    {
        for (&hc, slot) in html_chars.iter().zip(out.iter_mut()) {
            *slot = Some(MappedChar::Text(TextAnchor::single(hc)));
        }
        return Some(());
    }

    // Case 3: HTML whitespace collapsing (`!preserve_ws` consecutive ASCII
    // whitespace characters like `\r\n  ` collapse to a single `' '`).
    let mut collapsed: Vec<(char, TextAnchor)> = Vec::new();
    let mut i = 0usize;
    while i < html_chars.len() {
        let hc = html_chars[i];
        if !hc.preserve_ws && is_html_ascii_ws(hc.ch) {
            let mut spans: Vec<(usize, usize)> = vec![(hc.raw_start, hc.raw_end)];
            let primary_node = hc.text_node_idx;
            i += 1;
            while i < html_chars.len()
                && !html_chars[i].preserve_ws
                && is_html_ascii_ws(html_chars[i].ch)
            {
                let next = html_chars[i];
                let last = spans.last_mut().unwrap();
                if next.raw_start == last.1 {
                    last.1 = next.raw_end;
                } else {
                    spans.push((next.raw_start, next.raw_end));
                }
                i += 1;
            }
            collapsed.push((
                ' ',
                TextAnchor {
                    spans,
                    text_node_idx: primary_node,
                },
            ));
        } else {
            collapsed.push((hc.ch, TextAnchor::single(hc)));
            i += 1;
        }
    }

    if collapsed.len() == text_ws.len()
        && text_ws.iter().zip(collapsed.iter()).all(|(&tc, (hc, _))| {
            matches!(
                (tc, *hc),
                (' ' | '\u{00a0}', ' ' | '\u{00a0}') | ('\t', '\t')
            )
        })
    {
        for ((_, anchor), slot) in collapsed.into_iter().zip(out.iter_mut()) {
            *slot = Some(MappedChar::Text(anchor));
        }
        return Some(());
    }

    None
}

/// Maximum number of `\n` characters plausibly represented by structural tags
/// in an internal gap between two pieces of content.
fn count_internal_break_capacity(html_gap: &[StreamItem]) -> usize {
    let mut br_count = 0usize;
    let mut block_closes = 0usize;
    let mut block_opens = 0usize;
    for item in html_gap {
        match item {
            StreamItem::ExplicitBr => br_count += 1,
            StreamItem::BlockBoundary { is_close: true } => block_closes += 1,
            StreamItem::BlockBoundary { is_close: false } => block_opens += 1,
            _ => {}
        }
    }
    // Each block transition (`</p><p>` or `</p>` or `<p>`) commonly produces 1 or 2 newlines
    // depending on the browser/editor (`innerText` uses `\n\n` for `<p>`).
    let block_transitions = block_closes.max(block_opens);
    block_transitions * 2 + br_count * 2
}

fn count_edge_break_capacity(html_gap: &[StreamItem], is_leading: bool) -> usize {
    let mut br_count = 0usize;
    let mut block_closes = 0usize;
    for item in html_gap {
        match item {
            StreamItem::ExplicitBr => br_count += 1,
            StreamItem::BlockBoundary { is_close: true } => block_closes += 1,
            _ => {}
        }
    }
    if is_leading {
        // An opening `<p>` before text produces 0 leading newlines; only `<br>` or
        // a closed empty block `<p></p>` produces leading newlines.
        block_closes * 2 + br_count
    } else {
        // A closing `</p>` or trailing `<br>` at the end of a selection often
        // corresponds to 1 trailing `\r\n` in `CF_UNICODETEXT`.
        block_closes * 2 + br_count * 2
    }
}

// ============================================================================
// Stage 5: Two-Level Myers Diff (Line -> Token -> Char Refinement)
// ============================================================================

fn split_line_ranges(chars: &[char]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut start = 0usize;
    for (i, &c) in chars.iter().enumerate() {
        if c == '\n' {
            ranges.push((start, i));
            start = i + 1;
        }
    }
    ranges.push((start, chars.len()));
    ranges
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DiffOp {
    Delete(usize, usize),
    Insert(usize, usize, usize),
    Replace(usize, usize, usize, usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum RawMyersOp {
    Equal(usize, usize, usize),
    Delete(usize, usize),
    Insert(usize, usize, usize),
}

/// Tokenize a single line (no `\n`) into word / whitespace / single-punctuation
/// slices (as char index ranges) for fast Myers diffing.
fn tokenize_line(chars: &[char]) -> Vec<(usize, usize)> {
    let mut toks = Vec::new();
    let mut i = 0usize;
    while i < chars.len() {
        let start = i;
        let c = chars[i];
        if c.is_alphanumeric() {
            i += 1;
            while i < chars.len() && chars[i].is_alphanumeric() {
                i += 1;
            }
        } else if is_inline_plain_ws(c) {
            i += 1;
            while i < chars.len() && is_inline_plain_ws(chars[i]) {
                i += 1;
            }
        } else {
            i += 1;
        }
        toks.push((start, i));
    }
    toks
}

/// Compute minimal edit operations for one line (`orig` -> `corr`), using
/// prefix/suffix stripping, token-level Myers diff, and char-level refinement
/// on each replaced hunk so formatting tags inside/adjacent to words stay intact.
fn diff_line(orig: &[char], corr: &[char]) -> Vec<DiffOp> {
    // Strip exact common prefix and suffix first.
    let mut prefix = 0usize;
    while prefix < orig.len() && prefix < corr.len() && orig[prefix] == corr[prefix] {
        prefix += 1;
    }
    let mut suffix = 0usize;
    while suffix < orig.len() - prefix
        && suffix < corr.len() - prefix
        && orig[orig.len() - 1 - suffix] == corr[corr.len() - 1 - suffix]
    {
        suffix += 1;
    }

    let orig_mid = &orig[prefix..orig.len() - suffix];
    let corr_mid = &corr[prefix..corr.len() - suffix];

    if orig_mid.is_empty() && corr_mid.is_empty() {
        return Vec::new();
    }
    if orig_mid.is_empty() {
        return vec![DiffOp::Insert(prefix, prefix, prefix + corr_mid.len())];
    }
    if corr_mid.is_empty() {
        return vec![DiffOp::Delete(prefix, prefix + orig_mid.len())];
    }

    let orig_toks = tokenize_line(orig_mid);
    let corr_toks = tokenize_line(corr_mid);
    let orig_slices: Vec<&[char]> = orig_toks.iter().map(|&(s, e)| &orig_mid[s..e]).collect();
    let corr_slices: Vec<&[char]> = corr_toks.iter().map(|&(s, e)| &corr_mid[s..e]).collect();

    let tok_ops = myers_diff(&orig_slices, &corr_slices, 1024);
    let coarse = coalesce_ops_to_char_ranges(&tok_ops, &orig_toks, &corr_toks, prefix, prefix);

    // Refine each Replace hunk at the character level (bounded size) so minor
    // spelling/punctuation edits touch only the exact differing characters.
    let mut refined = Vec::with_capacity(coarse.len());
    for op in coarse {
        match op {
            DiffOp::Replace(os, oe, cs, ce) if (oe - os) <= 256 && (ce - cs) <= 256 => {
                let sub_orig = &orig[os..oe];
                let sub_corr = &corr[cs..ce];
                let char_ops = myers_diff(sub_orig, sub_corr, 256);
                let char_ranges_o: Vec<(usize, usize)> =
                    (0..sub_orig.len()).map(|i| (i, i + 1)).collect();
                let char_ranges_c: Vec<(usize, usize)> =
                    (0..sub_corr.len()).map(|i| (i, i + 1)).collect();
                let sub =
                    coalesce_ops_to_char_ranges(&char_ops, &char_ranges_o, &char_ranges_c, os, cs);
                refined.extend(sub);
            }
            other => refined.push(other),
        }
    }
    refined
}

fn coalesce_ops_to_char_ranges(
    raw: &[RawMyersOp],
    orig_toks: &[(usize, usize)],
    corr_toks: &[(usize, usize)],
    orig_base: usize,
    corr_base: usize,
) -> Vec<DiffOp> {
    let tok_orig_pos = |idx: usize| -> usize {
        if idx < orig_toks.len() {
            orig_base + orig_toks[idx].0
        } else if let Some(&(_, end)) = orig_toks.last() {
            orig_base + end
        } else {
            orig_base
        }
    };
    let tok_corr_pos = |idx: usize| -> usize {
        if idx < corr_toks.len() {
            corr_base + corr_toks[idx].0
        } else if let Some(&(_, end)) = corr_toks.last() {
            corr_base + end
        } else {
            corr_base
        }
    };

    let mut out = Vec::new();
    let mut i = 0usize;
    while i < raw.len() {
        match raw[i] {
            RawMyersOp::Equal(_, _, _) => {
                i += 1;
            }
            RawMyersOp::Delete(os, oe) => {
                let mut d_start = os;
                let mut d_end = oe;
                let mut ins_range: Option<(usize, usize)> = None;
                i += 1;
                while i < raw.len() {
                    match raw[i] {
                        RawMyersOp::Delete(s, e) => {
                            d_start = d_start.min(s);
                            d_end = d_end.max(e);
                            i += 1;
                        }
                        RawMyersOp::Insert(_, cs, ce) => {
                            ins_range = Some(match ins_range {
                                None => (cs, ce),
                                Some((a, b)) => (a.min(cs), b.max(ce)),
                            });
                            i += 1;
                        }
                        RawMyersOp::Equal(_, _, _) => break,
                    }
                }
                let co_s = tok_orig_pos(d_start);
                let co_e = tok_orig_pos(d_end);
                if let Some((cs, ce)) = ins_range {
                    out.push(DiffOp::Replace(
                        co_s,
                        co_e,
                        tok_corr_pos(cs),
                        tok_corr_pos(ce),
                    ));
                } else {
                    out.push(DiffOp::Delete(co_s, co_e));
                }
            }
            RawMyersOp::Insert(op, cs, ce) => {
                let mut c_start = cs;
                let mut c_end = ce;
                let mut del_range: Option<(usize, usize)> = None;
                i += 1;
                while i < raw.len() {
                    match raw[i] {
                        RawMyersOp::Insert(_, s, e) => {
                            c_start = c_start.min(s);
                            c_end = c_end.max(e);
                            i += 1;
                        }
                        RawMyersOp::Delete(os, oe) => {
                            del_range = Some(match del_range {
                                None => (os, oe),
                                Some((a, b)) => (a.min(os), b.max(oe)),
                            });
                            i += 1;
                        }
                        RawMyersOp::Equal(_, _, _) => break,
                    }
                }
                let cc_s = tok_corr_pos(c_start);
                let cc_e = tok_corr_pos(c_end);
                if let Some((os, oe)) = del_range {
                    out.push(DiffOp::Replace(
                        tok_orig_pos(os),
                        tok_orig_pos(oe),
                        cc_s,
                        cc_e,
                    ));
                } else {
                    out.push(DiffOp::Insert(tok_orig_pos(op), cc_s, cc_e));
                }
            }
        }
    }
    out
}

/// Bounded Myers O((N + M) D) diff returning raw Equal / Delete / Insert ops.
/// Falls back to Delete-all + Insert-all if edit distance exceeds `max_d`.
fn myers_diff<T: Eq>(a: &[T], b: &[T], max_d_cap: usize) -> Vec<RawMyersOp> {
    let n = a.len();
    let m = b.len();
    if n == 0 && m == 0 {
        return Vec::new();
    }
    if n == 0 {
        return vec![RawMyersOp::Insert(0, 0, m)];
    }
    if m == 0 {
        return vec![RawMyersOp::Delete(0, n)];
    }

    let max_d = (n + m).min(max_d_cap);
    let offset = max_d;
    let mut v = vec![0usize; 2 * max_d + 1];
    let mut trace: Vec<Vec<u32>> = Vec::new();
    let mut found_d: Option<usize> = None;

    'outer: for d in 0..=max_d {
        let di = d as isize;
        let mut k = -di;
        while k <= di {
            let idx = (k + offset as isize) as usize;
            let mut x = if k == -di || (k != di && v[idx - 1] < v[idx + 1]) {
                v[idx + 1]
            } else {
                v[idx - 1] + 1
            };
            let mut y = (x as isize - k) as usize;
            while x < n && y < m && a[x] == b[y] {
                x += 1;
                y += 1;
            }
            v[idx] = x;
            if x >= n && y >= m {
                found_d = Some(d);
                trace.push(
                    v[offset - d..=offset + d]
                        .iter()
                        .map(|&val| val as u32)
                        .collect(),
                );
                break 'outer;
            }
            k += 2;
        }
        trace.push(
            v[offset - d..=offset + d]
                .iter()
                .map(|&val| val as u32)
                .collect(),
        );
    }

    let Some(final_d) = found_d else {
        return vec![RawMyersOp::Delete(0, n), RawMyersOp::Insert(n, 0, m)];
    };

    // Backtrack shortest edit script.
    let mut ops_rev: Vec<RawMyersOp> = Vec::new();
    let mut x = n;
    let mut y = m;

    for d in (1..=final_d).rev() {
        let prev = &trace[d - 1];
        let prev_off = (d - 1) as isize;
        let prev_at = |diag: isize| -> usize { prev[(diag + prev_off) as usize] as usize };

        let k = x as isize - y as isize;
        let di = d as isize;
        let prev_k = if k == -di || (k != di && prev_at(k - 1) < prev_at(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = prev_at(prev_k);
        let prev_y = (prev_x as isize - prev_k) as usize;

        let (mid_x, mid_y) = if prev_k == k + 1 {
            (prev_x, prev_y + 1) // Insert from b
        } else {
            (prev_x + 1, prev_y) // Delete from a
        };

        if x > mid_x {
            ops_rev.push(RawMyersOp::Equal(mid_x, mid_y, x - mid_x));
        }
        if prev_k == k + 1 {
            ops_rev.push(RawMyersOp::Insert(prev_x, prev_y, mid_y));
        } else {
            ops_rev.push(RawMyersOp::Delete(prev_x, mid_x));
        }
        x = prev_x;
        y = prev_y;
    }

    if x > 0 {
        ops_rev.push(RawMyersOp::Equal(0, 0, x));
    }

    ops_rev.reverse();
    ops_rev
}

// ============================================================================
// Stage 6: Convert Diff Ops to Non-Overlapping Text-Node Byte Patches
// ============================================================================

#[derive(Debug, Clone)]
struct BytePatch {
    start: usize,
    end: usize,
    replacement: String,
}

#[allow(clippy::too_many_arguments)]
fn collect_line_patches(
    orig_line_start: usize,
    orig_line_end: usize,
    corr_line_start: usize,
    orig_chars: &[char],
    corr_chars: &[char],
    mapped: &[MappedChar],
    ops: &[DiffOp],
    patches: &mut Vec<BytePatch>,
) -> Option<()> {
    for op in ops {
        match *op {
            DiffOp::Delete(rel_os, rel_oe) => {
                let os = orig_line_start + rel_os;
                let oe = orig_line_start + rel_oe;
                emit_delete_spans(&mapped[os..oe], patches)?;
            }
            DiffOp::Insert(rel_pos, rel_cs, rel_ce) => {
                let pos = orig_line_start + rel_pos;
                let cs = corr_line_start + rel_cs;
                let ce = corr_line_start + rel_ce;
                let inserted: String = corr_chars[cs..ce].iter().collect();
                let insert_byte = choose_insertion_byte(
                    pos,
                    orig_line_start,
                    orig_line_end,
                    orig_chars,
                    mapped,
                    &inserted,
                )?;
                patches.push(BytePatch {
                    start: insert_byte,
                    end: insert_byte,
                    replacement: escape_html_text(&inserted),
                });
            }
            DiffOp::Replace(rel_os, rel_oe, rel_cs, rel_ce) => {
                let os = orig_line_start + rel_os;
                let oe = orig_line_start + rel_oe;
                let cs = corr_line_start + rel_cs;
                let ce = corr_line_start + rel_ce;
                let inserted: String = corr_chars[cs..ce].iter().collect();
                emit_replace_spans(&mapped[os..oe], &escape_html_text(&inserted), patches)?;
            }
        }
    }
    Some(())
}

fn collect_contiguous_byte_runs(mapped_slice: &[MappedChar]) -> Option<Vec<(usize, usize)>> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for item in mapped_slice {
        let MappedChar::Text(anchor) = item else {
            return None;
        };
        for &(s, e) in &anchor.spans {
            if let Some(last) = runs.last_mut()
                && s == last.1
            {
                last.1 = e;
            } else {
                runs.push((s, e));
            }
        }
    }
    Some(runs)
}

fn emit_delete_spans(mapped_slice: &[MappedChar], patches: &mut Vec<BytePatch>) -> Option<()> {
    let runs = collect_contiguous_byte_runs(mapped_slice)?;
    for (start, end) in runs {
        patches.push(BytePatch {
            start,
            end,
            replacement: String::new(),
        });
    }
    Some(())
}

fn emit_replace_spans(
    mapped_slice: &[MappedChar],
    escaped_replacement: &str,
    patches: &mut Vec<BytePatch>,
) -> Option<()> {
    let runs = collect_contiguous_byte_runs(mapped_slice)?;
    let (&(first_s, first_e), rest) = runs.split_first()?;
    patches.push(BytePatch {
        start: first_s,
        end: first_e,
        replacement: escaped_replacement.to_string(),
    });
    for &(start, end) in rest {
        patches.push(BytePatch {
            start,
            end,
            replacement: String::new(),
        });
    }
    Some(())
}

/// Choose the exact byte position inside an existing text node where an
/// insertion at `orig_pos` should land, respecting inline style boundaries
/// (e.g. italic title followed by normal space).
fn choose_insertion_byte(
    orig_pos: usize,
    line_start: usize,
    line_end: usize,
    orig_chars: &[char],
    mapped: &[MappedChar],
    inserted: &str,
) -> Option<usize> {
    let prev = if orig_pos > line_start {
        match &mapped[orig_pos - 1] {
            MappedChar::Text(a) => Some((orig_chars[orig_pos - 1], a)),
            _ => None,
        }
    } else {
        None
    };
    let next = if orig_pos < line_end {
        match &mapped[orig_pos] {
            MappedChar::Text(a) => Some((orig_chars[orig_pos], a)),
            _ => None,
        }
    } else {
        None
    };

    match (prev, next) {
        (Some((_, pa)), None) => Some(pa.last_end()),
        (None, Some((_, na))) => Some(na.first_start()),
        (None, None) => None,
        (Some((pc, pa)), Some((nc, na))) => {
            if pa.text_node_idx == na.text_node_idx {
                return Some(pa.last_end());
            }
            let first_ins = inserted.chars().next()?;
            let last_ins = inserted.chars().last()?;
            // Word continuation (e.g. `<i>Agreemen</i><span> was</span>` + `t`) -> attach to prev.
            if pc.is_alphanumeric() && first_ins.is_alphanumeric() {
                return Some(pa.last_end());
            }
            // Word prefix (e.g. `<span>an </span><i>example</i>` + `un`) -> attach to next.
            if nc.is_alphanumeric() && last_ins.is_alphanumeric() {
                return Some(na.first_start());
            }
            // Keep surrounding normal whitespace styling rather than bleeding inline formatting.
            if is_inline_plain_ws(pc) {
                return Some(pa.last_end());
            }
            if is_inline_plain_ws(nc) {
                return Some(na.first_start());
            }
            Some(pa.last_end())
        }
    }
}

fn apply_byte_patches(fragment: &str, mut patches: Vec<BytePatch>) -> Option<String> {
    if patches.is_empty() {
        return Some(fragment.to_string());
    }
    patches.sort_by_key(|p| (p.start, p.end));

    let mut out = String::with_capacity(fragment.len());
    let mut cursor = 0usize;
    for patch in patches {
        if patch.start < cursor
            || patch.start > patch.end
            || patch.end > fragment.len()
            || !fragment.is_char_boundary(patch.start)
            || !fragment.is_char_boundary(patch.end)
        {
            return None;
        }
        out.push_str(&fragment[cursor..patch.start]);
        out.push_str(&patch.replacement);
        cursor = patch.end;
    }
    out.push_str(&fragment[cursor..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_cf_html(body_fragment: &str, source_url: Option<&str>) -> Vec<u8> {
        let doc = format!(
            "<html>\r\n<body>\r\n<!--StartFragment-->{body_fragment}<!--EndFragment-->\r\n</body>\r\n</html>"
        );
        let frag_start = doc.find(body_fragment).unwrap();
        let frag_end = frag_start + body_fragment.len();
        pack_cf_html(&doc, frag_start, frag_end, source_url).unwrap()
    }

    #[test]
    fn cf_html_roundtrip_and_utf8_offsets() {
        let frag = "<p>Caf\u{00e9} \u{2014} \u{201c}Hello\u{201d}</p>";
        let packed = make_cf_html(frag, Some("https://docs.google.com/document/d/123"));
        assert_eq!(*packed.last().unwrap(), 0);

        let parsed = parse_cf_html(&packed).expect("valid CF_HTML");
        assert_eq!(parsed.fragment(), frag);
        assert_eq!(
            parsed.source_url,
            Some("https://docs.google.com/document/d/123")
        );
    }

    #[test]
    fn cf_html_rejects_malformed_offsets_and_non_char_boundaries() {
        assert!(parse_cf_html(b"").is_none());
        assert!(parse_cf_html(b"not a header").is_none());

        // Non-UTF-8 char boundary inside multi-byte em-dash.
        let frag = "<p>\u{2014}</p>";
        let doc = format!("<html><body><!--StartFragment-->{frag}<!--EndFragment--></body></html>");
        let packed = pack_cf_html(&doc, 32, 32 + frag.len(), None).unwrap();
        let mut bad = String::from_utf8(packed[..packed.len() - 1].to_vec()).unwrap();
        // Shift StartFragment by +4 into middle of U+2014 (3-byte char at offset +3).
        let parsed = parse_cf_html(&packed).unwrap();
        let bad_sf = parsed.frag_start_in_doc + 105 + 4;
        bad = bad.replace(
            &format!("StartFragment:{:010}", parsed.frag_start_in_doc + 105),
            &format!("StartFragment:{bad_sf:010}"),
        );
        assert!(parse_cf_html(bad.as_bytes()).is_none());
    }

    #[test]
    fn google_docs_job1_preserves_italics_indent_and_guid_wrapper() {
        let frag = concat!(
            r#"<b style="font-weight:normal;" id="docs-internal-guid-abcdef">"#,
            r#"<p dir="ltr" style="line-height:2.4;text-indent: 36pt;margin-top:0pt;margin-bottom:0pt;">"#,
            r#"<span style="font-size:12pt;font-family:'Times New Roman',serif;font-weight:400;font-style:normal;white-space:pre;white-space:pre-wrap;">Under the </span>"#,
            r#"<span style="font-size:12pt;font-family:'Times New Roman',serif;font-weight:400;font-style:italic;white-space:pre;white-space:pre-wrap;">The Belfast Agreement</span>"#,
            r#"<span style="font-size:12pt;font-family:'Times New Roman',serif;font-weight:400;font-style:normal;white-space:pre;white-space:pre-wrap;"> and </span>"#,
            r#"<span style="font-size:12pt;font-family:'Times New Roman',serif;font-weight:400;font-style:italic;white-space:pre;white-space:pre-wrap;">In re Dillon</span>"#,
            r#"<span style="font-size:12pt;font-family:'Times New Roman',serif;font-weight:400;font-style:normal;white-space:pre;white-space:pre-wrap;">, the court argue that victims deserves remedy.</span>"#,
            r#"</p></b>"#,
        );
        let cf = make_cf_html(frag, None);
        let original = "Under the The Belfast Agreement and In re Dillon, the court argue that victims deserves remedy.";
        let corrected = "Under The Belfast Agreement and In re Dillon, the court argued that victims deserve remedy.";

        let patched_bytes =
            patch_cf_html(&cf, original, corrected).expect("should patch Google Docs HTML");
        let parsed = parse_cf_html(&patched_bytes).expect("reparse");
        let out = parsed.fragment();

        // Docs re-inserts its cached original when the guid matches its last
        // copy, so the patched payload must never carry the guid.
        assert!(!out.contains("docs-internal-guid"));
        assert!(out.contains(r#"<b style="font-weight:normal;">"#));
        assert!(out.contains("text-indent: 36pt"));
        assert!(out.contains(r#"font-style:italic;white-space:pre;white-space:pre-wrap;">The Belfast Agreement</span>"#));
        assert!(out.contains(
            r#"font-style:italic;white-space:pre;white-space:pre-wrap;">In re Dillon</span>"#
        ));
        assert!(out.contains("the court argued that victims deserve remedy."));
        assert!(!out.contains("the The"));
    }

    #[test]
    fn strips_docs_guid_and_shifts_fragment_offsets() {
        let html = r#"<html><body><!--StartFragment--><meta charset="utf-8"><b style="x" id="docs-internal-guid-1a2b"><p>Hi</p></b><!--EndFragment--></body></html>"#;
        let fs = html.find("<meta").unwrap();
        let fe = html.find("<!--EndFragment").unwrap();
        let (out, (ds, de)) = strip_editor_clipboard_ids(html, fs, fe);
        assert!(!out.contains("docs-internal-guid"));
        assert_eq!(ds, 0);
        assert_eq!(
            &out[fs - ds..fe - de],
            r#"<meta charset="utf-8"><b style="x"><p>Hi</p></b>"#
        );

        // Text that merely mentions the marker (no attribute context) is untouched.
        let prose = r#"<p>see id="docs-internal-guid-x" here</p>"#;
        let (kept, _) = strip_editor_clipboard_ids(prose, 0, prose.len());
        assert_eq!(kept, prose);
    }

    #[test]
    fn google_docs_job2_preserves_bold_heading_and_indented_normal_body() {
        let frag = concat!(
            r#"<b style="font-weight:normal;" id="docs-internal-guid-99999">"#,
            r#"<p dir="ltr" style="line-height:2.4;margin-top:0pt;margin-bottom:0pt;">"#,
            r#"<span style="font-size:12pt;font-family:'Times New Roman',serif;font-weight:700;font-style:normal;white-space:pre;white-space:pre-wrap;">Framework 2: Global Justice</span>"#,
            r#"</p>"#,
            r#"<p dir="ltr" style="line-height:2.4;text-indent: 36pt;margin-top:0pt;margin-bottom:0pt;">"#,
            r#"<span style="font-size:12pt;font-family:'Times New Roman',serif;font-weight:400;font-style:normal;white-space:pre;white-space:pre-wrap;">Beitz (2003) argue that international institution create obligations.</span>"#,
            r#"</p></b>"#,
        );
        let cf = make_cf_html(frag, None);

        // Both without trailing CRLF and with trailing CRLF (as Google Docs puts on CF_UNICODETEXT).
        for suffix in ["", "\r\n"] {
            let original = format!(
                "Framework 2: Global Justice\r\nBeitz (2003) argue that international institution create obligations.{suffix}"
            );
            let corrected = format!(
                "Framework 2: Global Justice\r\nBeitz (2003) argues that international institutions create obligations.{suffix}"
            );

            let patched = patch_cf_html(&cf, &original, &corrected)
                .expect("should patch multi-paragraph Google Docs HTML");
            let parsed = parse_cf_html(&patched).unwrap();
            let out = parsed.fragment();

            assert!(out.contains(r#"font-weight:700;font-style:normal;white-space:pre;white-space:pre-wrap;">Framework 2: Global Justice</span>"#));
            assert!(out.contains(r#"text-indent: 36pt"#));
            assert!(out.contains(r#"font-weight:400;font-style:normal;white-space:pre;white-space:pre-wrap;">Beitz (2003) argues that international institutions create obligations.</span>"#));
            // Must not inject any spurious <br> or extra <p>.
            assert_eq!(out.matches("<p ").count(), 2);
            assert!(!out.contains("<br"));
        }
    }

    #[test]
    fn word_mso_html_handles_style_blocks_comments_wrapping_and_entities() {
        let doc = concat!(
            "<html><head><style>p.MsoNormal { margin: 0; }</style></head><body>",
            "<!--StartFragment-->",
            "<!--[if gte mso 9]><xml><w:WordDocument/></xml><![endif]-->",
            "<p class=MsoNormal>Beitz &amp; Rawls\r\n  argue &ldquo;justice&rdquo; requires&nbsp;fairnes.<o:p></o:p></p>",
            "<!--EndFragment--></body></html>",
        );
        let sf = doc.find("<!--[if").unwrap();
        let ef = doc.find("<!--EndFragment-->").unwrap();
        let cf = pack_cf_html(doc, sf, ef, None).unwrap();

        let original = "Beitz & Rawls argue \u{201c}justice\u{201d} requires fairness."
            .replace("fairness", "fairnes");
        let corrected =
            "Beitz and Rawls argued \u{201c}justice\u{201d} requires fairness & equity.";

        let patched = patch_cf_html(&cf, &original, corrected).expect("should patch Word HTML");
        let parsed = parse_cf_html(&patched).unwrap();
        let out = parsed.fragment();

        assert!(
            parsed
                .html_doc
                .contains("<style>p.MsoNormal { margin: 0; }</style>")
        );
        assert!(out.contains("Beitz and Rawls"));
        assert!(out.contains("&ldquo;justice&rdquo;"));
        assert!(out.contains("requires&nbsp;fairness &amp; equity."));
        assert!(out.contains("<o:p></o:p>"));
    }

    #[test]
    fn boundary_insertions_respect_inline_formatting() {
        // 1. Word suffix attaches to preceding italic span.
        let h1 = "<span>The </span><i>Agreemen</i><span> was signed.</span>";
        let p1 = patch_html_fragment(h1, "The Agreemen was signed.", "The Agreement was signed.")
            .expect("suffix inside italic");
        assert_eq!(
            p1,
            "<span>The </span><i>Agreement</i><span> was signed.</span>"
        );

        // 2. Punctuation after italic title attaches to following normal span.
        let h2 = "<i>In re Dillon</i><span> the court held.</span>";
        let p2 = patch_html_fragment(
            h2,
            "In re Dillon the court held.",
            "In re Dillon, the court held.",
        )
        .expect("comma outside italic");
        assert_eq!(p2, "<i>In re Dillon</i><span>, the court held.</span>");

        // 3. Inserted normal word before italic attaches to preceding normal space.
        let h3 = "<span>In </span><i>Belfast</i><span> today.</span>";
        let p3 = patch_html_fragment(h3, "In Belfast today.", "In the Belfast today.")
            .expect("word stays normal before italic");
        assert_eq!(p3, "<span>In the </span><i>Belfast</i><span> today.</span>");
    }

    #[test]
    fn html_escaping_and_numeric_entities_roundtrip() {
        let frag = r#"<p>It&#39;s a &#x201c;test&#x201d; of a &lt; b.</p>"#;
        let original = "It's a \u{201c}test\u{201d} of a < b.";
        let corrected = "It's a \u{201c}test\u{201d} of a < c & d > e.";

        let patched = patch_html_fragment(frag, original, corrected).expect("patch with escaping");
        assert!(patched.contains("&#39;"));
        assert!(patched.contains("&#x201c;test&#x201d;"));
        assert!(patched.contains("&lt; c &amp; d &gt; e."));
    }

    #[test]
    fn chrome_links_br_and_apple_interchange_newline() {
        let frag = concat!(
            r#"<p>See <a href="https://example.com">this resorce</a> for detail.</p>"#,
            r#"<p><br></p>"#,
            r#"<p>Second line<br>after soft break.</p>"#,
            r#"<br class="Apple-interchange-newline">"#,
        );
        let original = "See this resorce for detail.\n\nSecond line\nafter soft break.";
        let corrected = "See this resource for details.\n\nSecond line\nafter a soft break.";

        let patched = patch_html_fragment(frag, original, corrected).expect("patch chrome html");
        assert!(patched.contains(r#"<a href="https://example.com">this resource</a>"#));
        assert!(patched.contains("for details."));
        assert!(patched.contains("<p><br></p>"));
        assert!(patched.contains("Second line<br>after a soft break."));
    }

    #[test]
    fn fails_closed_on_alignment_mismatch_or_structural_changes() {
        let frag = "<p>First paragraph.</p><p>Second paragraph.</p>";

        // Original doesn't match HTML text -> fail closed.
        assert!(
            patch_html_fragment(
                frag,
                "Different text.\nSecond paragraph.",
                "Different text!\nSecond paragraph."
            )
            .is_none()
        );

        // Structural merge (newline removed) -> fail closed.
        assert!(
            patch_html_fragment(
                frag,
                "First paragraph.\nSecond paragraph.",
                "First paragraph. Second paragraph."
            )
            .is_none()
        );

        // Structural split (newline added) -> fail closed.
        assert!(
            patch_html_fragment(
                frag,
                "First paragraph.\nSecond paragraph.",
                "First\nparagraph.\nSecond paragraph."
            )
            .is_none()
        );

        // Deleting an entire paragraph's text -> fail closed.
        assert!(
            patch_html_fragment(
                frag,
                "First paragraph.\nSecond paragraph.",
                "\nSecond paragraph."
            )
            .is_none()
        );

        // HTML missing newline present in original -> fail closed.
        assert!(
            patch_html_fragment("<p>First Second</p>", "First\nSecond", "First\nSecond!").is_none()
        );

        // Unclosed comment / tag -> fail closed.
        assert!(patch_html_fragment("<p>Hello <!-- unclosed", "Hello", "Hello!").is_none());
        assert!(patch_html_fragment("<p>Hello <span", "Hello", "Hello!").is_none());
        assert!(patch_html_fragment("<style>body{}</p>", "Hello", "Hello!").is_none());
    }

    #[test]
    fn cross_tag_word_replacement_stays_well_formed() {
        let frag = "<p><span>hel</span><b>lo</b> world</p>";
        let patched = patch_html_fragment(frag, "hello world", "greetings world")
            .expect("cross-tag replace remains well-formed");
        assert_eq!(patched, "<p><span>greetings</span><b></b> world</p>");
    }

    #[test]
    fn macos_document_patch_works_without_cf_html_header() {
        let html = "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><style>b{color:red}</style></head><body><p><b>Heading</b></p><p>Body txt.</p></body></html>";
        let patched = patch_html_document(html, "Heading\nBody txt.", "Heading\nBody text.")
            .expect("macos html doc patch");
        assert!(patched.contains("<style>b{color:red}</style>"));
        assert!(patched.contains("<p><b>Heading</b></p><p>Body text.</p>"));
    }

    #[test]
    fn style_attribute_detection_ignores_class_names_and_handles_lists_and_cap() {
        let frag = r#"<ul><li><p><span class="my-style" style="white-space:pre-wrap;">Item  one</span></p></li><li><p><span class="my-style" style="white-space:pre-wrap;">Item  twoo</span></p></li></ul>"#;
        let patched = patch_html_fragment(frag, "Item  one\nItem  twoo", "Item  one\nItem  two")
            .expect("list with class containing 'style' and preserved double spaces");
        assert!(patched.contains(">Item  one</span>"));
        assert!(patched.contains(">Item  two</span>"));

        // Oversize payload (> 2 MiB) fails closed.
        let huge = vec![b'a'; MAX_RICH_HTML_BYTES + 1];
        assert!(patch_cf_html(&huge, "a", "b").is_none());
    }
}
