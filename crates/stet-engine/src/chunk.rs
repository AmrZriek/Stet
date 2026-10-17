//! Sequential chunk-planning primitives for context-overflow-only correction.
//!
//! A chunk boundary is a byte offset just after one of the document's own line breaks.
//! That is the only structural split this policy admits, and it is safe by construction:
//! a line break is ASCII, so the offset can never split a UTF-8 scalar, and generated
//! protection markers contain no line break, so it can never split a protected marker.
//! Nothing here guesses at sentence or word boundaries.
use crate::EngineError;
use std::ops::Range;

/// One planned chunk of the masked selection.
pub(crate) struct Chunk {
    /// Source range sent to the model: the chunk without its trailing whitespace run.
    pub content: Range<usize>,
    /// The exact source whitespace run that ends the chunk. A chat template may trim a
    /// reply's trailing whitespace, so the known source bytes are restored instead of
    /// trusting the model with a separator it is allowed to drop.
    pub trailing: String,
}

/// Byte offsets just after each line break in the text, in document order.
pub(crate) fn boundaries(text: &str) -> Vec<usize> {
    text.match_indices('\n')
        .map(|(index, _)| index + 1)
        .collect()
}

/// The chunk content without its trailing whitespace run, and that run.
pub(crate) fn split_trailing(text: &str) -> (&str, &str) {
    let content = text.trim_end();
    (content, &text[content.len()..])
}

/// The generated content delimiters and the masked selection inside the user message.
pub(crate) fn split_wrapped(user: &str) -> Result<(&str, &str, &str), EngineError> {
    let (begin, rest) = user.split_once('\n').ok_or(EngineError::Protocol)?;
    let (masked, end) = rest.rsplit_once('\n').ok_or(EngineError::Protocol)?;
    let prefix = begin.strip_suffix("_BEGIN").ok_or(EngineError::Protocol)?;
    if end != format!("{prefix}_END") {
        return Err(EngineError::Protocol);
    }
    Ok((begin, end, masked))
}

/// The same delimiter pair, wrapped around one chunk's content.
pub(crate) fn wrap(begin: &str, end: &str, content: &str) -> String {
    format!("{begin}\n{content}\n{end}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boundaries_are_only_after_line_breaks_and_never_inside_a_scalar() {
        let text = "a\r\n𝄞𝄞\n \"]\nlast";
        let offsets = boundaries(text);
        assert_eq!(offsets, vec![3, 12, 16]);
        for offset in offsets {
            assert!(text.is_char_boundary(offset));
            assert_eq!(&text[offset - 1..offset], "\n");
        }
    }

    #[test]
    fn trailing_whitespace_is_preserved_exactly_and_content_never_ends_in_it() {
        for text in ["text", "text\n", "text \r\n\r\n", "𝄞 \n", " \n\t "] {
            let (content, trailing) = split_trailing(text);
            assert_eq!(
                format!("{content}{trailing}"),
                text,
                "reassembly of {text:?}"
            );
            assert!(!content.ends_with(char::is_whitespace) || content.is_empty());
        }
    }

    #[test]
    fn generated_delimiters_round_trip_through_one_chunk() {
        let user = "STET_CONTENT_0_BEGIN\nhello\nworld\nSTET_CONTENT_0_END";
        let (begin, end, masked) = split_wrapped(user).unwrap();
        assert_eq!(begin, "STET_CONTENT_0_BEGIN");
        assert_eq!(end, "STET_CONTENT_0_END");
        assert_eq!(masked, "hello\nworld");
        assert_eq!(
            wrap(begin, end, masked),
            "STET_CONTENT_0_BEGIN\nhello\nworld\nSTET_CONTENT_0_END"
        );
        for broken in [
            "no newlines",
            "BEGIN\nonly",
            "X_BEGIN\nmasked\nY_END",
            "X_NOT_BEGIN\nmasked\nX_END",
        ] {
            assert_eq!(split_wrapped(broken).err(), Some(EngineError::Protocol));
        }
    }
}
