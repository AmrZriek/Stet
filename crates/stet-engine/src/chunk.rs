//! Sequential planning for measured overflow and explicit line-layout recovery.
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
    let bytes = text.as_bytes();
    bytes
        .iter()
        .enumerate()
        .filter_map(|(index, byte)| {
            (*byte == b'\n' || (*byte == b'\r' && bytes.get(index + 1) != Some(&b'\n')))
                .then_some(index + 1)
        })
        .collect()
}

/// The chunk content without its trailing whitespace run, and that run.
pub(crate) fn split_trailing(text: &str) -> (&str, &str) {
    let content = text.trim_end();
    (content, &text[content.len()..])
}

/// Explicit owner-requested recovery: each nonblank source line is a generation
/// unit, while its exact following whitespace/separators never go through a model.
pub(crate) fn each_line(text: &str) -> Vec<Chunk> {
    let mut chunks: Vec<Chunk> = Vec::new();
    let mut start = 0;
    for end in boundaries(text)
        .into_iter()
        .chain(std::iter::once(text.len()))
    {
        if end == start {
            continue;
        }
        let (content, trailing) = split_trailing(&text[start..end]);
        if content.is_empty() && !chunks.is_empty() {
            chunks
                .last_mut()
                .expect("checked")
                .trailing
                .push_str(trailing);
        } else {
            chunks.push(Chunk {
                content: start..start + content.len(),
                trailing: trailing.into(),
            });
        }
        start = end;
    }
    chunks
}

/// A line may not move its protected markers to another line. Final admission
/// still reconstructs and checks the complete original document independently.
pub(crate) fn same_markers(source: &str, output: &str) -> bool {
    fn markers(text: &str) -> Vec<&str> {
        text.match_indices("__STET_")
            .map(|(start, _)| {
                let rest = &text[start + 7..];
                rest.find("__")
                    .map_or(&text[start..], |end| &text[start..start + 7 + end + 2])
            })
            .collect()
    }
    markers(source) == markers(output)
}

/// Restore only omitted source whitespace. Added line breaks remain a structural failure,
/// just as they are on the unchunked reconstruction path.
pub(crate) fn restore_trailing<'a>(
    output: &'a str,
    trailing: &str,
) -> Result<&'a str, EngineError> {
    fn breaks(text: &str) -> usize {
        let mut previous = None;
        text.bytes()
            .filter(|byte| {
                let is_break = *byte == b'\r' || (*byte == b'\n' && previous != Some(b'\r'));
                previous = Some(*byte);
                is_break
            })
            .count()
    }
    let content = output.trim_end();
    if breaks(&output[content.len()..]) > breaks(trailing) {
        return Err(EngineError::Admission(
            stet_v2_core::correction::CorrectionError::Protection(
                stet_v2_core::protection::ProtectionError::LayoutMismatch,
            ),
        ));
    }
    Ok(content)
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
    fn each_line_preserves_exact_blank_lines_and_separators() {
        for source in [
            "first\nsecond",
            "first\r\n\r\nsecond\r\n",
            "\n \r\nfirst\rsecond",
            "first\n\n\nlast",
        ] {
            let plan = each_line(source);
            let assembled: String = plan
                .iter()
                .map(|part| format!("{}{}", &source[part.content.clone()], part.trailing))
                .collect();
            assert_eq!(assembled, source);
            assert!(
                plan.iter()
                    .all(|part| !source[part.content.clone()].contains(['\r', '\n']))
            );
        }
        assert!(same_markers("x __STET_0_0__", "y __STET_0_0__"));
        assert!(!same_markers("x __STET_0_0__", "y"));
        assert!(!same_markers("x", "y __STET_0_0__"));
    }

    #[test]
    fn boundaries_are_only_after_line_breaks_and_never_inside_a_scalar() {
        let text = "a\r\n𝄞𝄞\n \"]\nlast";
        let offsets = boundaries(text);
        assert_eq!(offsets, vec![3, 12, 16]);
        for offset in offsets {
            assert!(text.is_char_boundary(offset));
            assert_eq!(&text[offset - 1..offset], "\n");
        }
        // CRLF stays one boundary; standalone CR is the same logical break
        // used by protection admission and native delivery.
        assert_eq!(boundaries("a\rb\r\nc\nd\r"), vec![2, 5, 7, 9]);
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
    fn restored_tail_never_hides_an_added_logical_break() {
        for separator in ["\n", "\r", "\r\n"] {
            assert_eq!(
                restore_trailing(&format!("text{separator}"), separator),
                Ok("text")
            );
            assert!(restore_trailing(&format!("text{separator}{separator}"), separator).is_err());
            assert!(restore_trailing(&format!("text{separator}"), "").is_err());
        }
        assert_eq!(restore_trailing("text  ", "\n"), Ok("text"));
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
