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
        let prefix = (0_u64..)
            .map(|nonce| format!("__STET_{nonce}_"))
            .find(|prefix| !original.contains(prefix))
            .expect("finite source has an unused marker namespace");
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
        let mut before = 0;
        let mut after = 0;
        for (_, span) in &self.atoms {
            let atom = &self.original[span.clone()];
            // Repeated visible atoms cannot be identified reliably by plain text positions.
            let expected = self
                .atoms
                .iter()
                .filter(|(_, range)| &self.original[range.clone()] == atom)
                .count();
            if previous.match_indices(atom).count() != expected {
                return Err(ProtectionError::AmbiguousEdit);
            }
            if edited.match_indices(atom).count() != expected {
                return Err(ProtectionError::MarkerMismatch);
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
                &syntax_signature(edited)? == expected
            } else {
                xml_signature(edited)? == xml_signature(&self.original)?
            };
            if !matches {
                return Err(ProtectionError::SyntaxMismatch);
            }
        }
        Ok(())
    }

    /// Every marker must survive once, in order, and the text must come back with its own
    /// line breaks: a model that merges or splits lines changes the document, so that is
    /// refused rather than repaired. No fuzzy repair or semantic gate.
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
            let original_tail = &self.original[self.original.trim_end().len()..];
            let result_tail = result.trim_end().len();
            if line_breaks(&result[result_tail..]) > line_breaks(original_tail) {
                return Err(ProtectionError::LayoutMismatch);
            }
            result.truncate(result_tail);
            result.push_str(original_tail);
            // The document-level boundary (a BOM and leading blank lines) is likewise exact
            // original bytes, not editable content: a model that trimmed or echoed it is
            // restored, while blank lines it added there stay refused.
            let boundary = &self.original[..boundary_offset(&self.original)];
            let leading = result.len()
                - result
                    .trim_start_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}')
                    .len();
            if line_breaks(&result[..leading]) > line_breaks(boundary) {
                return Err(ProtectionError::LayoutMismatch);
            }
            if !boundary.is_empty() {
                // A body may echo the boundary's BOM without its blank lines; the BOM is not
                // whitespace, so it is stripped explicitly before the boundary is prepended.
                let body = result
                    .strip_prefix(boundary)
                    .unwrap_or(&result[leading..])
                    .to_owned();
                result = format!("{boundary}{body}");
            }
            if break_runs(&result) != break_runs(&self.original) {
                return Err(ProtectionError::LayoutMismatch);
            }
        }
        if let Some(expected) = &self.syntax {
            let matches = if keep_layout {
                &syntax_signature(&result)? == expected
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

/// Keep the ordered runs of separators (including blank lines), not just a total.
/// Clamps runs of consecutive blank lines > 2 to 2 (run.min(2)), preventing paragraph
/// blank-line normalization from triggering LayoutMismatch.
fn break_runs(text: &str) -> Vec<usize> {
    let mut runs = Vec::new();
    let mut count = 0;
    for ch in stet_v2_wire::logical_chars(text) {
        if ch == '\n' {
            count += 1;
        } else if !ch.is_whitespace() && count != 0 {
            runs.push(count.min(2));
            count = 0;
        }
    }
    if count != 0 {
        runs.push(count.min(2));
    }
    runs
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
    r"|\b(?:https?://|ftp://|ssh://|file:///|www\.)[^\s]+",
    r"|\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b",
    r"|&(?:#[0-9]+|#x[0-9A-Fa-f]+|[A-Za-z_:][A-Za-z0-9_:.-]*);",
    r"|\b[A-Za-z]:[\\/][^\s]+",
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

/// CommonMark's source ranges define editable prose. Everything outside prose ranges
/// remains an exact source atom; entire code and links override label/text events.
fn markdown_spans(source: &str) -> Result<Vec<Range<usize>>, ProtectionError> {
    use pulldown_cmark::{Event, Options, Parser, Tag};
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS;
    let mut prose = Vec::new();
    let mut whole = Vec::new();
    for (event, range) in Parser::new_ext(source, options).into_offset_iter() {
        match event {
            Event::Text(_) | Event::Html(_) | Event::InlineHtml(_) => prose.push(range),
            Event::Code(_) => whole.push(range),
            Event::Start(
                Tag::Link { .. } | Tag::Image { .. } | Tag::CodeBlock(_) | Tag::MetadataBlock(_),
            ) => whole.push(range),
            _ => {}
        }
    }
    prose.sort_by_key(|range| (range.start, range.end));
    let mut spans = whole.clone();
    let mut offset = 0;
    for range in prose {
        if range.start > offset {
            spans.push(offset..range.start);
        }
        offset = offset.max(range.end);
    }
    if offset < source.len() {
        spans.push(offset..source.len());
    }
    // Parsed whole links are safe. A recognizable but unresolved fragment cannot be
    // treated as ordinary prose without guessing its missing destination syntax.
    static LINK_OPEN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"!?\[[^\]\n]*\]\(").expect("static link opening"));
    for opening in LINK_OPEN.find_iter(source) {
        if !whole
            .iter()
            .any(|range| range.start <= opening.start() && range.end >= opening.end())
            && !HAZARDS
                .find_iter(source)
                .any(|m| m.start() <= opening.start() && m.end() >= opening.end())
        {
            return Err(ProtectionError::UnsupportedSyntax);
        }
    }
    Ok(spans)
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
        let mut reader = Reader::from_str(&lexical[start..]);
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        let event = reader
            .read_event()
            .map_err(|_| ProtectionError::UnsupportedSyntax)?;
        let end = start + reader.buffer_position() as usize;
        match event {
            Event::Eof | Event::Text(_) => return Err(ProtectionError::UnsupportedSyntax),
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
    spans.extend(markdown_spans(source)?);
    spans.extend(ENTITIES.find_iter(source).map(|m| m.range()));
    spans.sort_by_key(|span| (span.start, span.end));
    Ok(span_tokens(source, spans))
}

fn xml_signature(source: &str) -> Result<Vec<String>, ProtectionError> {
    Ok(span_tokens(source, xml_spans(source)?))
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
                ',' | '.' | '!' | '?' | ';' | ':' | '\'' | '"' | '’' | '‘' | '”' | '“'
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
            if is_prose_punct(last) {
                trimmed = trimmed[..trimmed.len() - last.len_utf8()].trim_end();
            } else {
                break;
            }
        }
        return trimmed.to_string();
    }
    token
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
        let line = rest.find('\n').map_or(rest.len(), |index| index + 1);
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
    let Some(opening) = rest.find('\n').map(|index| index + 1) else {
        return Ok(None);
    };
    if rest[..opening].trim() != "---" {
        return Ok(None);
    }
    let mut cursor = start + opening;
    let mut closing = None;
    while cursor < original.len() {
        let rest = &original[cursor..];
        let line = rest.find('\n').map_or(rest.len(), |index| index + 1);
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
