use regex::{Regex, RegexSet};
use std::ops::Range;
use std::sync::LazyLock;

pub const MAX_INPUT_SCALARS: usize = 100_000;

/// Words in masked prose, excluding complete protected markers. Byte ranges retain all
/// original separators; spelling adapters never reconstruct formatting from model output.
pub fn spelling_word_spans(masked: &str) -> Vec<Range<usize>> {
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"__STET_[0-9]+_[0-9]+__|[\p{L}\p{M}]+(?:['’][\p{L}\p{M}]+)*")
            .expect("static spelling word pattern")
    });
    WORDS
        .find_iter(masked)
        .filter(|word| !word.as_str().starts_with("__STET_"))
        .map(|word| word.range())
        .collect()
}

/// A spelling edit stays one word in the original script. Unsupported scripts are kept
/// unchanged rather than treating a translation/transliteration as a spelling correction.
pub fn same_spelling_script(original: &str, replacement: &str) -> bool {
    static SCRIPTS: LazyLock<RegexSet> = LazyLock::new(|| {
        let names = [
            "Latin",
            "Greek",
            "Cyrillic",
            "Arabic",
            "Hebrew",
            "Han",
            "Hiragana",
            "Katakana",
            "Hangul",
            "Devanagari",
            "Bengali",
            "Tamil",
            "Telugu",
            "Gujarati",
            "Gurmukhi",
            "Kannada",
            "Malayalam",
            "Sinhala",
            "Thai",
            "Lao",
            "Tibetan",
            "Myanmar",
            "Khmer",
            "Georgian",
            "Armenian",
            "Ethiopic",
        ];
        let mut patterns: Vec<String> = names.iter().map(|name| format!(r"\p{{{name}}}")).collect();
        let known = patterns.join("");
        patterns.push(format!(r"[\p{{L}}--[{known}]]"));
        RegexSet::new(patterns).expect("static spelling script patterns")
    });
    let spans = spelling_word_spans(replacement);
    if spans.len() != 1 || spans[0] != (0..replacement.len()) {
        return false;
    }
    let source: Vec<_> = SCRIPTS.matches(original).into_iter().collect();
    !source.is_empty()
        && !source.contains(&(SCRIPTS.len() - 1))
        && source == SCRIPTS.matches(replacement).into_iter().collect::<Vec<_>>()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtectionError {
    EmptySelection,
    TooLarge,
    InvalidSpan,
    InvalidTerms,
    MarkerMismatch,
    LayoutMismatch,
    SyntaxMismatch,
    EmptyOutput,
    AmbiguousEdit,
    UnsupportedSyntax,
}

/// Exact UTF-8 ranges supplied by an adapter, not reserialized syntax.
pub struct ProtectedDocument {
    original: String,
    masked: String,
    prefix: String,
    atoms: Vec<(String, Range<usize>)>,
    syntax: Option<Vec<String>>,
}

/// Display-only restoration of complete known markers. It has no admission or
/// edit authority; incomplete marker suffixes stay hidden until the next delta.
pub struct StreamPreview {
    prefix: String,
    atoms: Vec<(String, String)>,
}

impl StreamPreview {
    pub fn render(&self, raw: &str) -> String {
        let mut shown = String::new();
        let mut rest = raw;
        while let Some(start) = rest.find(&self.prefix) {
            shown.push_str(&rest[..start]);
            rest = &rest[start..];
            let after = &rest[self.prefix.len()..];
            let Some(end) = after.find("__") else {
                // This can be a split marker. Foreign/malformed completed text
                // remains diagnostic text and will still fail final admission.
                if after
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || byte == b'_')
                {
                    return shown;
                }
                shown.push_str(&rest[..self.prefix.len()]);
                rest = after;
                continue;
            };
            let marker_len = self.prefix.len() + end + 2;
            let marker = &rest[..marker_len];
            if let Some((_, original)) = after[..end]
                .parse::<usize>()
                .ok()
                .and_then(|index| self.atoms.get(index))
                .filter(|(known, _)| known == marker)
            {
                shown.push_str(original);
            } else {
                shown.push_str(marker);
            }
            rest = &rest[marker_len..];
        }
        let visible_end = rest
            .char_indices()
            .rev()
            .take_while(|(index, _)| rest.len() - index < self.prefix.len())
            .filter_map(|(index, _)| self.prefix.starts_with(&rest[index..]).then_some(index))
            .last()
            .unwrap_or(rest.len());
        shown.push_str(&rest[..visible_end]);
        shown
    }
}

impl ProtectedDocument {
    pub fn stream_preview(&self) -> StreamPreview {
        StreamPreview {
            prefix: self.prefix.clone(),
            atoms: self
                .protected()
                .map(|(marker, original)| (marker.to_owned(), original.to_owned()))
                .collect(),
        }
    }
    pub fn from_spans(
        original: &str,
        mut spans: Vec<Range<usize>>,
    ) -> Result<Self, ProtectionError> {
        if original.trim().is_empty() {
            return Err(ProtectionError::EmptySelection);
        }
        if original.chars().count() > MAX_INPUT_SCALARS {
            return Err(ProtectionError::TooLarge);
        }
        for span in &spans {
            if span.start >= span.end || original.get(span.clone()).is_none() {
                return Err(ProtectionError::InvalidSpan);
            }
        }
        spans.sort_by_key(|s| (s.start, s.end));
        let mut merged: Vec<Range<usize>> = Vec::new();
        for span in spans {
            if let Some(last) = merged.last_mut()
                && span.start <= last.end
            {
                last.end = last.end.max(span.end);
            } else {
                merged.push(span);
            }
        }
        let prefix = pick_unused_prefix(original);
        let mut masked = String::new();
        let mut atoms = Vec::new();
        let mut offset = 0;
        for (id, span) in merged.into_iter().enumerate() {
            let marker = format!("{prefix}{id}__");
            masked.push_str(&original[offset..span.start]);
            masked.push_str(&marker);
            offset = span.end;
            atoms.push((marker, span));
        }
        masked.push_str(&original[offset..]);
        Ok(Self {
            original: original.to_owned(),
            masked,
            prefix,
            atoms,
            syntax: None,
        })
    }

    /// Marker token and the exact text it stands for, in document order. Diagnostics only:
    /// admission always goes through `reconstruct`.
    pub fn protected(&self) -> impl Iterator<Item = (&str, &str)> {
        self.atoms
            .iter()
            .map(|(marker, span)| (marker.as_str(), &self.original[span.clone()]))
    }

    pub fn original(&self) -> &str {
        &self.original
    }
    pub fn masked(&self) -> &str {
        &self.masked
    }

    /// Visible editor admission never guesses where a repeated protected atom came from.
    /// Initial review text is reconstructed first; manual edits retain its exact atom sequence.
    pub fn validate_edit(&self, previous: &str, edited: &str) -> Result<(), ProtectionError> {
        self.validate_edit_inner(previous, edited, true)
    }
    pub fn validate_notes_edit(&self, previous: &str, edited: &str) -> Result<(), ProtectionError> {
        self.validate_edit_inner(previous, edited, false)
    }
    fn validate_edit_inner(
        &self,
        previous: &str,
        edited: &str,
        keep_syntax: bool,
    ) -> Result<(), ProtectionError> {
        if edited.trim().is_empty() {
            return Err(ProtectionError::EmptyOutput);
        }
        if edited.chars().count() > MAX_INPUT_SCALARS {
            return Err(ProtectionError::TooLarge);
        }
        let mut expected_counts: std::collections::HashMap<&str, usize> =
            std::collections::HashMap::new();
        for (_, span) in &self.atoms {
            *expected_counts
                .entry(&self.original[span.clone()])
                .or_insert(0) += 1;
        }
        let mut verified_atoms: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut before = 0;
        let mut after = 0;
        for (_, span) in &self.atoms {
            let atom = &self.original[span.clone()];
            // Repeated visible atoms cannot be identified reliably by plain text positions.
            if verified_atoms.insert(atom) {
                let expected = expected_counts[atom];
                if previous.match_indices(atom).count() != expected {
                    return Err(ProtectionError::AmbiguousEdit);
                }
                if edited.match_indices(atom).count() != expected {
                    return Err(ProtectionError::MarkerMismatch);
                }
            }
            let old = previous[before..]
                .find(atom)
                .ok_or(ProtectionError::MarkerMismatch)?;
            let new = edited[after..]
                .find(atom)
                .ok_or(ProtectionError::MarkerMismatch)?;
            before += old + atom.len();
            after += new + atom.len();
        }
        if let Some(expected) = &self.syntax {
            let matches = if keep_syntax {
                syntax_signature_matches(&self.original, edited, expected)?
            } else {
                xml_signature(edited)? == xml_signature(&self.original)?
            };
            if !matches {
                return Err(ProtectionError::SyntaxMismatch);
            }
        }
        Ok(())
    }

    /// Every marker must survive once, in order, and document structure must stay intact:
    /// blank-line density drift (`\n` vs `\n\n`) is normalized back to the original's exact
    /// separators, and benign intra-paragraph / fused-list break insertions are admitted while
    /// paragraph drops, merges, headings/bullets invention, and reply wrappers remain refused.
    pub fn reconstruct(&self, output: &str) -> Result<String, ProtectionError> {
        self.reconstruct_inner(output, true)
    }

    /// Notes generation may add structure; exact ordered marker restoration and
    /// the source XML contract still apply. Ordinary corrections never use this.
    pub fn reconstruct_notes(&self, output: &str) -> Result<String, ProtectionError> {
        self.reconstruct_inner(output, false)
    }

    fn reconstruct_inner(
        &self,
        output: &str,
        keep_layout: bool,
    ) -> Result<String, ProtectionError> {
        if output.trim().is_empty() {
            return Err(ProtectionError::EmptyOutput);
        }
        let mut offset = 0;
        let mut result = String::new();
        for (marker, span) in &self.atoms {
            let remaining = &output[offset..];
            let next = remaining
                .find(&self.prefix)
                .ok_or(ProtectionError::MarkerMismatch)?;
            if !remaining[next..].starts_with(marker) {
                return Err(ProtectionError::MarkerMismatch);
            }
            result.push_str(&remaining[..next]);
            result.push_str(&self.original[span.clone()]);
            offset += next + marker.len();
        }
        if output[offset..].contains(&self.prefix) {
            return Err(ProtectionError::MarkerMismatch);
        }
        result.push_str(&output[offset..]);
        // A chat template may trim the reply's trailing whitespace. The original's own tail is known text, so it is
        // restored verbatim instead of refused - while breaks the model *added* to the tail
        // are its own structure change and stay refused.
        if keep_layout {
            // The document-level boundary (a BOM and leading blank lines) is exact original
            // bytes, not editable content: a model that trimmed or echoed it is restored,
            // while blank lines it added there stay refused.
            let boundary_end = boundary_offset(&self.original);
            let boundary = &self.original[..boundary_end];
            let original_tail_start = self.original.trim_end().len().max(boundary_end);
            let original_tail = &self.original[original_tail_start..];
            let leading = result.len()
                - result
                    .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
                    .len();
            if line_breaks(&result[..leading]) > line_breaks(boundary) {
                return Err(ProtectionError::LayoutMismatch);
            }
            let res_after_boundary = if !boundary.is_empty() {
                let fallback = boundary_offset(&result);
                result.strip_prefix(boundary).unwrap_or(&result[fallback..])
            } else {
                result.as_str()
            };
            let res_body_end = res_after_boundary.trim_end().len();
            if line_breaks(&res_after_boundary[res_body_end..]) > line_breaks(original_tail) {
                return Err(ProtectionError::LayoutMismatch);
            }
            let res_body = &res_after_boundary[..res_body_end];
            let orig_body = &self.original[boundary_end..original_tail_start];
            let reconciled_body =
                reconcile_body_breaks(orig_body, res_body, true).or_else(|_| {
                    if separator_runs(orig_body).is_empty() {
                        reflow_single_line_breaks(orig_body, res_body, &separator_runs(res_body))
                    } else {
                        Err(ProtectionError::LayoutMismatch)
                    }
                })?;
            result = format!("{boundary}{reconciled_body}{original_tail}");
        }
        if let Some(expected) = &self.syntax {
            let matches = if keep_layout {
                syntax_signature_matches(&self.original, &result, expected)?
            } else {
                xml_signature(&result)? == xml_signature(&self.original)?
            };
            if !matches {
                return Err(ProtectionError::SyntaxMismatch);
            }
        }
        Ok(result)
    }
}

/// Match the paste layer's definition, including standalone CR.
fn line_breaks(text: &str) -> usize {
    stet_v2_wire::logical_chars(text)
        .filter(|ch| *ch == '\n')
        .count()
}

/// Locate interior newline separator runs between non-whitespace content blocks.
/// Each tuple is `(start_byte, end_byte, logical_break_count)` spanning from the first
/// `\r`/`\n` to right after the last `\r`/`\n` of the run, leaving line indentation intact.
fn separator_runs(body: &str) -> Vec<(usize, usize, usize)> {
    let mut runs = Vec::new();
    let bytes = body.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let ch = body[i..].chars().next().expect("valid utf-8");
        if !ch.is_whitespace() && ch != '\u{feff}' {
            break;
        }
        i += ch.len_utf8();
    }
    while i < bytes.len() {
        while i < bytes.len() {
            let ch = body[i..].chars().next().expect("valid utf-8");
            if ch.is_whitespace() {
                break;
            }
            i += ch.len_utf8();
        }
        let mut first_break: Option<usize> = None;
        let mut last_break_end = 0;
        let mut count = 0;
        while i < bytes.len() {
            let ch = body[i..].chars().next().expect("valid utf-8");
            if !ch.is_whitespace() && ch != '\u{feff}' {
                break;
            }
            if ch == '\r' {
                if first_break.is_none() {
                    first_break = Some(i);
                }
                i += if bytes.get(i + 1) == Some(&b'\n') {
                    2
                } else {
                    1
                };
                last_break_end = i;
                count += 1;
            } else if ch == '\n' {
                if first_break.is_none() {
                    first_break = Some(i);
                }
                i += 1;
                last_break_end = i;
                count += 1;
            } else {
                i += ch.len_utf8();
            }
        }
        if i < bytes.len()
            && let Some(start) = first_break
        {
            runs.push((start, last_break_end, count));
        }
    }
    runs
}

fn dominant_newline(text: &str) -> &'static str {
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            if bytes.get(i + 1) == Some(&b'\n') {
                return "\r\n";
            }
            return "\r";
        }
        if bytes[i] == b'\n' {
            return "\n";
        }
        i += 1;
    }
    "\n"
}

fn leading_ordered_list_token(line: &str) -> Option<&str> {
    let trimmed = line.trim_start();
    let digit_len = trimmed.bytes().take_while(|b| b.is_ascii_digit()).count();
    if digit_len == 0 || digit_len > 6 {
        return None;
    }
    let rest = &trimmed[digit_len..];
    if matches!(rest.as_bytes().first(), Some(b'.' | b')'))
        && rest[1..].chars().next().is_some_and(char::is_whitespace)
    {
        Some(&trimmed[..digit_len + 1])
    } else {
        None
    }
}

fn markdown_block_prefix_count(text: &str) -> usize {
    text.split(['\r', '\n'])
        .filter(|raw_line| {
            let line = raw_line.trim_start();
            let hashes = line.bytes().take_while(|&b| b == b'#').count();
            let heading = (1..=6).contains(&hashes)
                && matches!(line.as_bytes().get(hashes), Some(b' ' | b'\t'));
            let bullet = line.starts_with("- ") || line.starts_with("* ") || line.starts_with("+ ");
            let quote = line == ">" || line.starts_with("> ");
            let fence = line.starts_with("```") || line.starts_with("~~~");
            heading || bullet || quote || fence
        })
        .count()
}

fn has_conversational_preamble_line(text: &str) -> bool {
    let first = text
        .split(['\r', '\n'])
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if first.is_empty() {
        return false;
    }
    const PREFIXES: &[&str] = &[
        "here is ",
        "here's ",
        "here are ",
        "sure,",
        "sure!",
        "sure:",
        "certainly,",
        "certainly!",
        "of course,",
        "below is ",
        "corrected:",
        "corrected text:",
        "corrected version:",
        "edited:",
        "edited text:",
        "edited version:",
        "revised:",
        "revised text:",
        "revised version:",
        "polished version:",
        "updated version:",
        "i have corrected",
        "i've corrected",
        "i corrected",
    ];
    PREFIXES.iter().any(|prefix| first.starts_with(prefix))
}

fn run_following<'a>(body: &'a str, runs: &[(usize, usize, usize)], idx: usize) -> &'a str {
    let start = runs[idx].1;
    let end = runs.get(idx + 1).map_or(body.len(), |r| r.0);
    &body[start..end]
}

fn align_runs(
    orig_body: &str,
    res_body: &str,
    orig_runs: &[(usize, usize, usize)],
    res_runs: &[(usize, usize, usize)],
) -> Option<Vec<Option<usize>>> {
    let mut orig_idx = 0;
    let mut mapping = Vec::with_capacity(res_runs.len());
    for (res_idx, &(_, _, res_count)) in res_runs.iter().enumerate() {
        let res_tok = leading_ordered_list_token(run_following(res_body, res_runs, res_idx));
        if orig_idx < orig_runs.len() {
            let orig_tok =
                leading_ordered_list_token(run_following(orig_body, orig_runs, orig_idx));
            if orig_tok == res_tok {
                mapping.push(Some(orig_idx));
                orig_idx += 1;
                continue;
            }
        }
        // Newly inserted break: allow ONLY a single line break immediately before a fused
        // ordered-list marker (`N. ` / `N) `) that lacked a preceding newline in `orig_body`.
        if res_count != 1 || res_tok.is_none() {
            return None;
        }
        mapping.push(None);
    }
    if orig_idx != orig_runs.len() {
        return None;
    }
    Some(mapping)
}

fn is_benign_break_insertion(
    orig_body: &str,
    res_body: &str,
    orig_runs: &[(usize, usize, usize)],
    res_runs: &[(usize, usize, usize)],
) -> Option<Vec<Option<usize>>> {
    let orig_blanks = orig_runs.iter().filter(|r| r.2 >= 2).count();
    let res_blanks = res_runs.iter().filter(|r| r.2 >= 2).count();
    if res_blanks > orig_blanks {
        return None;
    }
    if markdown_block_prefix_count(res_body) > markdown_block_prefix_count(orig_body) {
        return None;
    }
    if has_conversational_preamble_line(res_body) && !has_conversational_preamble_line(orig_body) {
        return None;
    }
    let orig_non_ws = orig_body.chars().filter(|c| !c.is_whitespace()).count();
    let res_non_ws = res_body.chars().filter(|c| !c.is_whitespace()).count();
    let max_runs = orig_runs.len() + (orig_non_ws / 40).max(6);
    if res_runs.len() > max_runs {
        return None;
    }
    if res_non_ws > orig_non_ws.saturating_mul(130) / 100 + 4 {
        return None;
    }
    if orig_non_ws >= 20 && res_non_ws < orig_non_ws.saturating_mul(70) / 100 {
        return None;
    }
    align_runs(orig_body, res_body, orig_runs, res_runs)
}

fn adjacent_words_before(text: &str, byte_index: usize) -> Option<String> {
    let mut chars: Vec<char> = text[..byte_index]
        .chars()
        .rev()
        .skip_while(|c| !c.is_alphanumeric())
        .take_while(|c| c.is_alphanumeric())
        .collect();
    if chars.is_empty() {
        return None;
    }
    chars.reverse();
    Some(
        chars
            .into_iter()
            .flat_map(char::to_lowercase)
            .collect::<String>(),
    )
}

fn adjacent_words_after(text: &str, byte_index: usize) -> Option<String> {
    let chars: Vec<char> = text[byte_index..]
        .chars()
        .skip_while(|c| !c.is_alphanumeric())
        .take_while(|c| c.is_alphanumeric())
        .collect();
    if chars.is_empty() {
        return None;
    }
    Some(
        chars
            .into_iter()
            .flat_map(char::to_lowercase)
            .collect::<String>(),
    )
}

fn edit_distance_within(a: &str, b: &str, tolerance: usize) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > tolerance {
        return false;
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    let mut current = vec![0usize; b.len() + 1];
    for (i, ca) in a.iter().enumerate() {
        current[0] = i + 1;
        let mut row_min = current[0];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            current[j + 1] = (previous[j] + cost)
                .min(previous[j + 1] + 1)
                .min(current[j] + 1);
            row_min = row_min.min(current[j + 1]);
        }
        if row_min > tolerance {
            return false;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[b.len()] <= tolerance
}

fn boundary_words_match(original: Option<String>, result: Option<String>) -> bool {
    match (original, result) {
        (None, None) => true,
        (Some(original), Some(result)) => {
            if original == result {
                return true;
            }
            let longest = original.chars().count().max(result.chars().count());
            if !(3..=128).contains(&longest) {
                return false;
            }
            let tolerance = if longest <= 4 {
                2
            } else {
                (longest / 3).max(1)
            };
            edit_distance_within(&original, &result, tolerance)
        }
        _ => false,
    }
}

/// A paragraph break is only matched when the words on both sides still identify the same
/// boundary. Equal counts alone cannot tell a preserved paragraph from a model that moved
/// break runs (e.g. swapped blank lines between paragraphs without changing the total).
fn boundary_anchors_match(
    orig_body: &str,
    res_body: &str,
    orig_run: (usize, usize, usize),
    res_run: (usize, usize, usize),
) -> bool {
    let (orig_start, orig_end, orig_count) = orig_run;
    let (res_start, res_end, _) = res_run;
    if orig_count < 2 {
        return true;
    }
    boundary_words_match(
        adjacent_words_before(orig_body, orig_start),
        adjacent_words_before(res_body, res_start),
    ) && boundary_words_match(
        adjacent_words_after(orig_body, orig_end),
        adjacent_words_after(res_body, res_end),
    )
}

fn reconcile_matched_runs(
    orig_body: &str,
    res_body: &str,
    orig_runs: &[(usize, usize, usize)],
    res_runs: &[(usize, usize, usize)],
    mapping: &[Option<usize>],
    keep_single_style: bool,
) -> Result<String, ProtectionError> {
    for (res_idx, &(_, _, res_count)) in res_runs.iter().enumerate() {
        let Some(orig_idx) = mapping[res_idx] else {
            continue;
        };
        let (_, _, orig_count) = orig_runs[orig_idx];
        if res_count > orig_count.max(2) {
            return Err(ProtectionError::LayoutMismatch);
        }
        if !boundary_anchors_match(orig_body, res_body, orig_runs[orig_idx], res_runs[res_idx]) {
            return Err(ProtectionError::LayoutMismatch);
        }
    }
    let nl = dominant_newline(orig_body);
    let mut out = String::with_capacity(res_body.len() + 16);
    let mut cursor = 0;
    for (res_idx, &(res_start, res_end, res_count)) in res_runs.iter().enumerate() {
        out.push_str(&res_body[cursor..res_start]);
        match mapping[res_idx] {
            Some(orig_idx) => {
                let (orig_start, orig_end, orig_count) = orig_runs[orig_idx];
                // Document admission allows a single style-normalized line ending to follow
                // the model's reply, as the delivery layer owns applied style. Chunk and
                // engine restoration always use the source slice, including CRLF and
                // whitespace inside blank-line runs or after a paragraph.
                if keep_single_style && orig_count == res_count && orig_count < 2 {
                    out.push_str(&res_body[res_start..res_end]);
                } else {
                    out.push_str(&orig_body[orig_start..orig_end]);
                }
            }
            None => out.push_str(nl),
        }
        cursor = res_end;
    }
    out.push_str(&res_body[cursor..]);
    Ok(out)
}

fn reconcile_body_breaks(
    orig_body: &str,
    res_body: &str,
    keep_matching_break_runs: bool,
) -> Result<String, ProtectionError> {
    let orig_runs = separator_runs(orig_body);
    let res_runs = separator_runs(res_body);
    if res_runs.len() == orig_runs.len() {
        let mapping: Vec<Option<usize>> = (0..orig_runs.len()).map(Some).collect();
        return reconcile_matched_runs(
            orig_body,
            res_body,
            &orig_runs,
            &res_runs,
            &mapping,
            keep_matching_break_runs,
        );
    }
    if res_runs.len() < orig_runs.len() {
        return Err(ProtectionError::LayoutMismatch);
    }
    if let Some(mapping) = is_benign_break_insertion(orig_body, res_body, &orig_runs, &res_runs) {
        return reconcile_matched_runs(
            orig_body,
            res_body,
            &orig_runs,
            &res_runs,
            &mapping,
            keep_matching_break_runs,
        );
    }
    Err(ProtectionError::LayoutMismatch)
}

/// A single source line has no interior layout to preserve. Some models reflow a long
/// dictated line into paragraphs even when asked to keep line breaks. For plain prose only,
/// restore that line's layout by joining the model's soft/paragraph breaks with one space.
/// Invented structure (Markdown blocks, ordered list items, chat framing), blank-heavy layout,
/// and excessive growth remain refused. Existing source breaks are never rewritten here.
fn reflow_single_line_breaks(
    orig_body: &str,
    res_body: &str,
    res_runs: &[(usize, usize, usize)],
) -> Result<String, ProtectionError> {
    if res_runs.is_empty()
        || orig_body.contains(['\r', '\n'])
        || markdown_block_prefix_count(orig_body) != 0
        || markdown_block_prefix_count(res_body) != 0
        || res_runs.iter().any(|&(_, _, count)| count > 2)
        || has_conversational_preamble_line(res_body)
    {
        return Err(ProtectionError::LayoutMismatch);
    }
    for &(_, end, _) in res_runs {
        let rest = &res_body[end..];
        let following = rest
            .find(['\r', '\n'])
            .map_or(rest, |line_end| &rest[..line_end])
            .trim_start();
        if leading_ordered_list_token(following).is_some() {
            return Err(ProtectionError::LayoutMismatch);
        }
    }
    let orig_non_ws = orig_body.chars().filter(|c| !c.is_whitespace()).count();
    let res_non_ws = res_body.chars().filter(|c| !c.is_whitespace()).count();
    if orig_non_ws == 0
        || res_non_ws > orig_non_ws.saturating_mul(130) / 100 + 4
        || res_non_ws < orig_non_ws.saturating_mul(70) / 100
    {
        return Err(ProtectionError::LayoutMismatch);
    }
    let mut joined = String::with_capacity(res_body.len());
    let mut cursor = 0;
    for &(start, end, _) in res_runs {
        let piece = if cursor == 0 {
            res_body[cursor..start].trim_end()
        } else {
            res_body[cursor..start].trim()
        };
        if !piece.is_empty() {
            if !joined.is_empty() {
                joined.push(' ');
            }
            joined.push_str(piece);
        }
        cursor = end;
    }
    let tail = res_body[cursor..].trim();
    if !tail.is_empty() {
        if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(tail);
    }
    Ok(joined)
}

/// Reconcile interior line breaks for one chunk before whole-document admission:
/// normalizes blank-line density drift back to `source`'s exact separator bytes and permits
/// benign fused-list break insertions while preserving `source`'s line-ending style.
pub fn reconcile_chunk_breaks(source: &str, output: &str) -> Option<String> {
    let src_lead = source.len() - source.trim_start_matches(['\r', '\n']).len();
    let src_tail_start = source.trim_end().len();
    let out_lead = output.len() - output.trim_start_matches(['\r', '\n']).len();
    let out_tail_start = output.trim_end().len();
    if line_breaks(&output[..out_lead]) > line_breaks(&source[..src_lead]) {
        return None;
    }
    let orig_body = &source[src_lead..src_tail_start.max(src_lead)];
    let res_body = &output[out_lead..out_tail_start.max(out_lead)];
    let reconciled = reconcile_body_breaks(orig_body, res_body, false)
        .or_else(|_| {
            if separator_runs(orig_body).is_empty() {
                reflow_single_line_breaks(orig_body, res_body, &separator_runs(res_body))
            } else {
                Err(ProtectionError::LayoutMismatch)
            }
        })
        .ok()?;
    Some(format!(
        "{}{}{}",
        &source[..src_lead],
        reconciled,
        &source[src_tail_start.max(src_lead)..]
    ))
}

// Narrow V1 inline-hazard adaptation: text_utils.py _INLINE_HAZARD_RE.
// Whole-link/code matching is conservative; a structured Notes parser is separate.
// These can carry markup-significant characters, so the XML lexical view blanks them:
// literal code/links may never introduce fake elements.
const MARKUP_HAZARDS: &str = concat!(
    r"(?s)```.*?(?:```|\z)|~~~.*?(?:~~~|\z)",
    r"|`[^`\n]*(?:`|\z)",
    r"|!?\[\[[^\]\n]*(?:\]\]|\z)",
    r"|!?\[[^\]\n]*\]\([^\)\n]*\)",
    r#"|\b(?:https?://|ftp://|ssh://|file:///|www\.)[^\s"'<>]+"#,
    r"|\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b",
    r"|&(?:#[0-9]+|#x[0-9A-Fa-f]+|[A-Za-z_:][A-Za-z0-9_:.-]*);",
    r#"|\b[A-Za-z]:[\\/][^\s"'<>]+"#,
    r"|(?:\.{1,2}/|/)[\w.-]+(?:/[\w.-]+)+",
    r"|\b[\p{L}_][\p{L}\p{N}_]*(?:_[\p{L}\p{N}_]+)+\b"
);
// Exact source atoms that can never contain markup characters. They stay out of the XML
// lexical view so a camelCase element or attribute name is still parsed as markup, and
// they are protected as whole spans like any other hazard.
const PLAIN_HAZARDS: &str = concat!(
    // Version numbers and semantic versions: 1.2.3, 2026.10.17, v2.0.0-beta.1, 10.0.0.1.
    r"|\bv?\d+(?:\.\d+){2,}(?:[-+][0-9A-Za-z][0-9A-Za-z.-]*)?\b",
    // Mixed-case identifiers: srcMainFile, myVariable, iPhone.
    r"|\b[a-z][A-Za-z0-9]*[A-Z][A-Za-z0-9]*\b",
    // Relative file paths with an extension (src/main.rs) and multi-segment paths (a/b/c).
    r"|\b[\w.-]+/[\w.-]+\.[A-Za-z][A-Za-z0-9]{0,7}\b",
    r"|\b[\w.-]+(?:/[\w.-]+){2,}"
);
static HAZARDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!("{MARKUP_HAZARDS}{PLAIN_HAZARDS}")).expect("static hazard pattern")
});
static MARKUP_HAZARD_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(MARKUP_HAZARDS).expect("static markup hazard pattern"));

type MarkdownParts = (Vec<Range<usize>>, Vec<(usize, &'static str)>);

/// CommonMark's source ranges define editable prose. Everything outside prose ranges
/// remains an exact source atom; entire code and links override label/text events.
fn markdown_parts(source: &str) -> Result<MarkdownParts, ProtectionError> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut prose = Vec::new();
    let mut whole = Vec::new();
    let mut hard_breaks = Vec::new();
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Text(_) | Event::Html(_) | Event::InlineHtml(_) => prose.push(range),
            Event::Code(_) => whole.push(range),
            Event::HardBreak => {
                let kind = if source[range.clone()].starts_with('\\') {
                    "\n\\"
                } else {
                    "\n "
                };
                hard_breaks.push((range.start, kind));
            }
            Event::Start(
                Tag::Link { .. } | Tag::Image { .. } | Tag::CodeBlock(_) | Tag::MetadataBlock(_),
            ) => whole.push(range),
            _ => {}
        }
    }
    prose.sort_by_key(|range| (range.start, range.end));
    let mut spans = whole.clone();
    // Exclude leading/trailing line breaks from non-prose syntax gaps so breaks before
    // list markers (`\n1. `, `\n- `), quotes, or headings stay literal in the masked text
    // rather than being swallowed into an opaque marker token.
    let push_gap = |spans: &mut Vec<Range<usize>>, mut start: usize, mut end: usize| {
        let bytes = source.as_bytes();
        while start < end && matches!(bytes[start], b'\r' | b'\n') {
            start += 1;
        }
        while end > start && matches!(bytes[end - 1], b'\r' | b'\n') {
            end -= 1;
        }
        if start < end {
            spans.push(start..end);
        }
    };
    let mut offset = 0;
    for range in prose {
        if range.start > offset {
            push_gap(&mut spans, offset, range.start);
        }
        offset = offset.max(range.end);
    }
    if offset < source.len() {
        push_gap(&mut spans, offset, source.len());
    }
    // Parsed whole links/code, XML spans, and hazard spans are safe; blank them before
    // checking for unresolved link openings so literal `[` inside inline code or XML
    // attributes before a valid link cannot form a false-positive `UnsupportedSyntax` span.
    static LINK_OPEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"!?\[[^\]\n]*\]\(").expect("static link opening"));
    let mut scan = source.as_bytes().to_vec();
    for range in &whole {
        for byte in &mut scan[range.clone()] {
            if !matches!(*byte, b'\r' | b'\n') {
                *byte = b' ';
            }
        }
    }
    if let Ok(xspans) = xml_spans(source) {
        for range in xspans {
            for byte in &mut scan[range] {
                if !matches!(*byte, b'\r' | b'\n') {
                    *byte = b' ';
                }
            }
        }
    }
    for matched in HAZARDS.find_iter(source) {
        for byte in &mut scan[matched.range()] {
            if !matches!(*byte, b'\r' | b'\n') {
                *byte = b' ';
            }
        }
    }
    let scan = String::from_utf8(scan).expect("complete UTF-8 ranges replaced by ASCII");
    if LINK_OPEN.is_match(&scan) {
        return Err(ProtectionError::UnsupportedSyntax);
    }
    Ok((spans, hard_breaks))
}

fn markdown_spans(source: &str) -> Result<Vec<Range<usize>>, ProtectionError> {
    markdown_parts(source).map(|(spans, _)| spans)
}

fn has_attr_quote(line_rest: &str) -> bool {
    let bytes = line_rest.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'=' {
            let mut j = i + 1;
            while j < bytes.len() && matches!(bytes[j], b' ' | b'\t') {
                j += 1;
            }
            if matches!(bytes.get(j), Some(b'\'' | b'"')) {
                return true;
            }
        }
    }
    false
}

/// Source-offset XML events protect syntax without normalizing or reserializing it.
/// Fragments may begin/end inside an element, but malformed token syntax is refused.
fn xml_spans(original: &str) -> Result<Vec<Range<usize>>, ProtectionError> {
    if !original.contains('<') {
        return Ok(Vec::new());
    }
    use quick_xml::{Reader, events::Event};
    let mut lexical = original.as_bytes().to_vec();
    for matched in MARKUP_HAZARD_RE.find_iter(original) {
        for byte in &mut lexical[matched.range()] {
            if *byte != b'\r' && *byte != b'\n' {
                *byte = b' ';
            }
        }
    }
    let lexical =
        String::from_utf8(lexical).expect("complete UTF-8 hazard ranges replaced by ASCII");
    let mut spans = Vec::new();
    let mut offset = 0;
    while let Some(next) = lexical[offset..].find('<') {
        let start = offset + next;
        // Comparisons are prose only between markup tokens. The reader consumes a
        // whole tag/comment/etc. before scanning again, so tag bodies are never repaired.
        if lexical[start + 1..].chars().next().is_none_or(|next| {
            next.is_whitespace() || next.is_ascii_digit() || "=<>+-".contains(next)
        }) {
            offset = start + 1;
            continue;
        }
        let preceded_by_expr = lexical[..start]
            .chars()
            .next_back()
            .is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, ')' | ']'));
        let before_trimmed = lexical[..start].trim_end_matches([' ', '\t']);
        let spaced_expr = before_trimmed.len() < start
            && before_trimmed
                .chars()
                .next_back()
                .is_some_and(|ch| ch.is_alphanumeric() || matches!(ch, ')' | ']'));
        let starts_tag_special = lexical[start + 1..]
            .chars()
            .next()
            .is_some_and(|ch| matches!(ch, '/' | '!' | '?'));
        let line_rest = lexical[start + 1..]
            .split(['\r', '\n'])
            .next()
            .unwrap_or("");
        let rhs_ident_len = line_rest
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
            .count();
        let is_prose_comparison = || {
            if starts_tag_special {
                return false;
            }
            if has_attr_quote(line_rest)
                || line_rest.contains('<')
                || line_rest
                    .split_whitespace()
                    .skip(1)
                    .take(1)
                    .any(|word| word.contains('='))
            {
                return false;
            }
            if preceded_by_expr {
                return true;
            }
            spaced_expr
                && rhs_ident_len == 1
                && line_rest.as_bytes()[0].is_ascii_alphabetic()
                && !line_rest.contains('>')
        };
        let mut reader = Reader::from_str(&lexical[start..]);
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        let event = match reader.read_event() {
            Ok(event) => event,
            Err(_) if is_prose_comparison() => {
                offset = start + 1;
                continue;
            }
            Err(_) => return Err(ProtectionError::UnsupportedSyntax),
        };
        let end = start + reader.buffer_position() as usize;
        match event {
            Event::Eof | Event::Text(_) if is_prose_comparison() => {
                offset = start + 1;
                continue;
            }
            Event::Eof | Event::Text(_) => return Err(ProtectionError::UnsupportedSyntax),
            Event::Start(_)
                if (preceded_by_expr
                    || (spaced_expr
                        && rhs_ident_len == 1
                        && !lexical[end..]
                            .contains(&format!("</{}>", &line_rest[..rhs_ident_len]))))
                    && !starts_tag_special
                    && end > start + 2
                    && original[start + 1..end - 1]
                        .chars()
                        .any(|ch| ch == ' ' || ch == '\t')
                    && !original[start + 1..end - 1]
                        .contains(['=', '\'', '"', '/', '<', '\r', '\n'])
                    && !has_attr_quote(line_rest) =>
            {
                // Unspaced or single-letter spaced prose comparisons like `a<b and c>d`
                // parse as a bare `Start` event in quick_xml's lazy attribute mode; keep them as ordinary prose.
                offset = start + 1;
                continue;
            }
            Event::Start(_) | Event::Empty(_) | Event::End(_)
                if original[start + 1..end].contains('<') =>
            {
                return Err(ProtectionError::UnsupportedSyntax);
            }
            // Includes exact tags/attributes, entities, comments, CDATA, PI and declarations.
            _ if start < end => spans.push(start..end),
            _ => {}
        }
        offset = end;
    }
    Ok(spans)
}

static ENTITIES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"&(?:#[0-9]+|#x[0-9A-Fa-f]+|[A-Za-z_:][A-Za-z0-9_:.-]*);")
        .expect("static entity pattern")
});
fn syntax_signature(source: &str) -> Result<Vec<String>, ProtectionError> {
    let mut spans = xml_spans(source)?;
    let (md_spans, hard_breaks) = markdown_parts(source)?;
    spans.extend(md_spans);
    spans.extend(ENTITIES.find_iter(source).map(|m| m.range()));
    spans.sort_by_key(|span| (span.start, span.end));
    let mut tokens = Vec::new();
    let mut hb_idx = 0;
    for span in spans {
        while hb_idx < hard_breaks.len() && hard_breaks[hb_idx].0 <= span.start {
            tokens.push(hard_breaks[hb_idx].1.to_owned());
            hb_idx += 1;
        }
        let token = signature_token(&source[span]);
        if !token.is_empty() {
            tokens.push(token);
        }
    }
    while hb_idx < hard_breaks.len() {
        tokens.push(hard_breaks[hb_idx].1.to_owned());
        hb_idx += 1;
    }
    Ok(tokens)
}

fn xml_signature(source: &str) -> Result<Vec<String>, ProtectionError> {
    let mut spans = xml_spans(source)?;
    spans.extend(ENTITIES.find_iter(source).map(|m| m.range()));
    spans.sort_by_key(|span| (span.start, span.end));
    Ok(span_tokens(source, spans))
}

fn is_ordered_list_number_token(token: &str) -> bool {
    !token.is_empty() && token.bytes().all(|b| b.is_ascii_digit())
}

fn source_number_marker_budget(original: &str, digits: &str) -> usize {
    let bytes = original.as_bytes();
    let mut count = 0;
    for (start, _) in original.match_indices(digits) {
        let end = start + digits.len();
        if bytes.get(end).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        if bytes.get(end) == Some(&b'.') && bytes.get(end + 1).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        if start > 0 && bytes[start - 1].is_ascii_digit() {
            // Allow fused list markers directly after a ratio like `10/102. ` or `9/102. `,
            // while preventing ordinary multi-digit numbers like `12.` from granting budget to `2`.
            let marker_punct = matches!(bytes.get(end), Some(b'.' | b')'));
            let mut run_start = start;
            while run_start > 0 && bytes[run_start - 1].is_ascii_digit() {
                run_start -= 1;
            }
            let after_ratio = run_start > 0 && bytes[run_start - 1] == b'/';
            if !(marker_punct && after_ratio) {
                continue;
            }
        }
        count += 1;
    }
    count
}

fn syntax_signature_matches(
    original: &str,
    candidate: &str,
    expected: &[String],
) -> Result<bool, ProtectionError> {
    let actual = syntax_signature(candidate)?;
    if actual == expected {
        return Ok(true);
    }
    if xml_signature(candidate)? != xml_signature(original)? {
        return Ok(false);
    }
    let expected_non_num: Vec<&str> = expected
        .iter()
        .map(String::as_str)
        .filter(|tok| !is_ordered_list_number_token(tok))
        .collect();
    let actual_non_num: Vec<&str> = actual
        .iter()
        .map(String::as_str)
        .filter(|tok| !is_ordered_list_number_token(tok))
        .collect();
    if actual_non_num != expected_non_num {
        return Ok(false);
    }
    let expected_num: Vec<&str> = expected
        .iter()
        .map(String::as_str)
        .filter(|tok| is_ordered_list_number_token(tok))
        .collect();
    let actual_num: Vec<&str> = actual
        .iter()
        .map(String::as_str)
        .filter(|tok| is_ordered_list_number_token(tok))
        .collect();
    if actual_num.len() < expected_num.len() {
        return Ok(false);
    }
    let mut exp_idx = 0;
    for tok in &actual_num {
        if exp_idx < expected_num.len() && *tok == expected_num[exp_idx] {
            exp_idx += 1;
        }
    }
    if exp_idx != expected_num.len() {
        return Ok(false);
    }
    let mut actual_counts: std::collections::HashMap<&str, usize> =
        std::collections::HashMap::new();
    for &tok in &actual_num {
        *actual_counts.entry(tok).or_insert(0) += 1;
    }
    let mut expected_counts: std::collections::HashMap<&str, usize> =
        std::collections::HashMap::new();
    for &tok in &expected_num {
        *expected_counts.entry(tok).or_insert(0) += 1;
    }
    for (tok, actual_count) in actual_counts {
        let expected_count = expected_counts.get(tok).copied().unwrap_or(0);
        if actual_count > expected_count
            && actual_count > source_number_marker_budget(original, tok)
        {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A run of whitespace between or around prose carries no syntax, so it produces no token.
/// Plain text therefore has an empty signature, and the model's own spacing (indentation on
/// the first line, soft-break padding) can never look like a markup change. Line structure is
/// still verified separately from the applied separator runs.
fn span_tokens(source: &str, spans: Vec<Range<usize>>) -> Vec<String> {
    spans
        .into_iter()
        .filter_map(|span| {
            let token = signature_token(&source[span]);
            (!token.is_empty()).then_some(token)
        })
        .collect()
}

/// The signature is a fingerprint of the source's syntax tokens, not of its spacing: the
/// model owns spacing (and the delivery layer owns line-ending style), while the applied
/// break structure is verified separately. Every construct whose internal whitespace is
/// meaningful is also masked as an atom and restored verbatim, so collapsing runs here
/// costs no protection.
fn signature_token(span: &str) -> String {
    let mut token = String::new();
    let mut spaced = false;
    for character in span.chars() {
        if character.is_whitespace() {
            spaced = true;
            continue;
        }
        if spaced && !token.is_empty() {
            token.push(' ');
        }
        spaced = false;
        token.push(character);
    }
    if !token.starts_with('<') && !(token.starts_with('&') && token.ends_with(';')) {
        let is_prose_punct = |c: char| {
            matches!(
                c,
                ',' | '.'
                    | '!'
                    | '?'
                    | ';'
                    | ':'
                    | '\''
                    | '"'
                    | '’'
                    | '‘'
                    | '”'
                    | '“'
                    | '('
                    | ')'
                    | '—'
                    | '–'
                    | '…'
                    | '«'
                    | '»'
                    | '¿'
                    | '¡'
            )
        };
        let mut trimmed = token.as_str();
        while let Some(first) = trimmed.chars().next() {
            // Preserve `!` when it opens Markdown image syntax (`![`).
            if is_prose_punct(first)
                && !(first == '!' && trimmed[first.len_utf8()..].starts_with('['))
            {
                trimmed = trimmed[first.len_utf8()..].trim_start();
            } else {
                break;
            }
        }
        while let Some(last) = trimmed.chars().next_back() {
            if is_prose_punct(last)
                && !(last == ')' && (trimmed.starts_with('[') || trimmed.starts_with("![")))
            {
                trimmed = trimmed[..trimmed.len() - last.len_utf8()].trim_end();
            } else {
                break;
            }
        }
        return trimmed.to_string();
    }
    token
}

fn pick_unused_prefix(original: &str) -> String {
    let mut used = std::collections::HashSet::new();
    let mut offset = 0;
    while let Some(pos) = original[offset..].find("__STET_") {
        let digits_start = offset + pos + "__STET_".len();
        let rest = &original[digits_start..];
        let digit_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
        if digit_len > 0
            && rest.as_bytes().get(digit_len) == Some(&b'_')
            && let Ok(nonce) = rest[..digit_len].parse::<u64>()
        {
            used.insert(nonce);
        }
        offset = digits_start;
    }
    let nonce = (0_u64..)
        .find(|n| !used.contains(n))
        .expect("finite source has an unused marker namespace");
    format!("__STET_{nonce}_")
}

fn next_line_len(rest: &str) -> Option<usize> {
    let bytes = rest.as_bytes();
    for (index, &byte) in bytes.iter().enumerate() {
        if byte == b'\n' {
            return Some(index + 1);
        }
        if byte == b'\r' {
            let len = if bytes.get(index + 1) == Some(&b'\n') {
                index + 2
            } else {
                index + 1
            };
            return Some(len);
        }
    }
    None
}

/// Byte offset of the document's first content line: a UTF-8 BOM and leading blank lines
/// are a document-level boundary, not content the model may rewrite.
fn boundary_offset(original: &str) -> usize {
    const BOM: char = '\u{FEFF}';
    let mut offset = if original.starts_with(BOM) {
        BOM.len_utf8()
    } else {
        0
    };
    while offset < original.len() {
        let rest = &original[offset..];
        let line = next_line_len(rest).unwrap_or(rest.len());
        if !rest[..line].trim().is_empty() {
            break;
        }
        offset += line;
    }
    offset
}

/// YAML frontmatter is exact source text, never parsed and reserialized: the whole block
/// is one atom. It is recognized at the document start and after a document-level boundary
/// (BOM or leading blank lines) whenever a closing `---`/`...` line exists. An unclosed
/// opener at the true document start is an unsupported document rather than metadata-looking
/// text exposed as editable prose; after a boundary the same bytes can be ordinary markdown
/// (a thematic break), so nothing is refused there.
fn frontmatter_span(original: &str) -> Result<Option<Range<usize>>, ProtectionError> {
    let start = boundary_offset(original);
    let rest = &original[start..];
    let Some(opening) = next_line_len(rest) else {
        return Ok(None);
    };
    if rest[..opening].trim() != "---" {
        return Ok(None);
    }
    let mut cursor = start + opening;
    let mut closing = None;
    while cursor < original.len() {
        let rest = &original[cursor..];
        let line = next_line_len(rest).unwrap_or(rest.len());
        cursor += line;
        if matches!(
            rest[..line].trim_end_matches(['\r', '\n']).trim_end(),
            "---" | "..."
        ) {
            closing = Some(cursor);
            break;
        }
    }
    match closing {
        Some(end) => Ok(Some(0..end)),
        None if start == 0 => Err(ProtectionError::UnsupportedSyntax),
        None => Ok(None),
    }
}

fn is_bidi_control(ch: char) -> bool {
    matches!(
        ch,
        '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'
    )
}

fn bidi_control_spans(original: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut run_start: Option<usize> = None;
    for (idx, ch) in original.char_indices() {
        if is_bidi_control(ch) {
            if run_start.is_none() {
                run_start = Some(idx);
            }
        } else if let Some(start) = run_start.take() {
            spans.push(start..idx);
        }
    }
    if let Some(start) = run_start {
        spans.push(start..original.len());
    }
    spans
}

/// Full Correction preserves source-offset Markdown atoms and XML lexical syntax.
/// This is conservative selection protection, not a parse-reserialize document converter.
pub fn full_correction(
    original: &str,
    terms: &[String],
) -> Result<ProtectedDocument, ProtectionError> {
    if original.trim().is_empty() {
        return Err(ProtectionError::EmptySelection);
    }
    if original.chars().count() > MAX_INPUT_SCALARS {
        return Err(ProtectionError::TooLarge);
    }
    if terms.len() > 200 || terms.iter().any(|s| s.is_empty() || s.chars().count() > 60) {
        return Err(ProtectionError::InvalidTerms);
    }
    let mut spans: Vec<_> = HAZARDS.find_iter(original).map(|m| m.range()).collect();
    spans.extend(markdown_spans(original)?);
    // Line breaks are deliberately NOT masked into marker tokens. Measured on the saved
    // Ling artifact: the model deletes a break token outright (merging the paragraphs)
    // while it preserves the text's real line breaks, so the break structure is passed
    // through literally and verified by logical separator runs in `reconstruct`.
    static LITERALS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\\[^\r\n]|#[\p{L}\p{N}_/-]+").expect("literal syntax atoms"));
    spans.extend(LITERALS.find_iter(original).map(|m| m.range()));
    spans.extend(xml_spans(original)?);
    spans.extend(bidi_control_spans(original));
    if let Some(frontmatter) = frontmatter_span(original)? {
        spans.push(frontmatter);
    }
    if !terms.is_empty() {
        let mut sorted = terms.to_vec();
        sorted.sort_by_key(|s| std::cmp::Reverse(s.len()));
        let pattern = format!(
            "(?i:{})",
            sorted
                .iter()
                .map(|s| regex::escape(s))
                .collect::<Vec<_>>()
                .join("|")
        );
        let matcher = Regex::new(&pattern).map_err(|_| ProtectionError::InvalidTerms)?;
        let mut anchored: Option<(Vec<Regex>, Option<RegexSet>)> = None;
        let word_char = |ch: char| ch.is_alphanumeric() || ch == '_';
        let bounded = |start: usize, end: usize| {
            !original[..start].chars().next_back().is_some_and(word_char)
                && !original[end..].chars().next().is_some_and(word_char)
        };
        let mut offset = 0;
        while let Some(found) = matcher.find_at(original, offset) {
            let start = found.start();
            if !original[..start].chars().next_back().is_some_and(word_char) {
                let mut end = bounded(start, found.end()).then_some(found.end());
                if sorted.len() > 1 {
                    if anchored.is_none() {
                        let patterns: Vec<_> = sorted
                            .iter()
                            .map(|term| format!(r"(?i:\A{})", regex::escape(term)))
                            .collect();
                        let candidates = patterns
                            .iter()
                            .map(|pattern| Regex::new(pattern))
                            .collect::<Result<_, _>>()
                            .map_err(|_| ProtectionError::InvalidTerms)?;
                        // If the combined set exceeds its own size limit, the
                        // individually validated expressions remain authoritative.
                        let set = RegexSet::new(&patterns).ok();
                        anchored = Some((candidates, set));
                    }
                    let (candidates, set) = anchored.as_ref().unwrap();
                    let matches = set.as_ref().map(|set| set.matches(&original[start..]));
                    for (index, candidate) in candidates.iter().enumerate() {
                        if matches
                            .as_ref()
                            .is_some_and(|matches| !matches.matched(index))
                        {
                            continue;
                        }
                        if let Some(hit) = candidate.find(&original[start..]) {
                            let candidate_end = start + hit.end();
                            if bounded(start, candidate_end)
                                && end.is_none_or(|previous| candidate_end > previous)
                            {
                                end = Some(candidate_end);
                            }
                        }
                    }
                }
                if let Some(end) = end {
                    spans.push(start..end);
                }
            }
            // Check overlapping matches too. A discarded or accepted match may
            // contain the start of another whole term with a later end.
            offset = start
                + original[start..]
                    .chars()
                    .next()
                    .expect("protected terms are nonempty")
                    .len_utf8();
        }
    }
    // A span holding nothing but whitespace stays in the prompt as real characters: there is
    // no syntax in it to protect, and a marker the model can drop is worse than none. The
    // saved Ling artifact drops exactly those - the mid-text break markers that refused the
    // owner's first multiline selection, and the trailing " \n" of the second - so breaks and
    // trailing whitespace stay literal and `reconstruct` verifies the applied separator runs
    // instead of trusting a token.
    fn whitespace_only(text: &str) -> bool {
        !text.is_empty() && text.chars().all(char::is_whitespace)
    }
    spans.retain(|span| !original.get(span.clone()).is_some_and(whitespace_only));
    let mut document = ProtectedDocument::from_spans(original, spans)?;
    document.syntax = Some(syntax_signature(original)?);
    Ok(document)
}
