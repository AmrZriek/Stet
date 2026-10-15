//! Qualified P2 serde adapters. Serde owns JSON grammar; Stet bounds wire policy.
pub mod codec;
pub mod integer_json;

/// Logical clipboard text: CRLF, CR and LF each represent one line break.
pub fn logical_chars(text: &str) -> impl Iterator<Item = char> + '_ {
    let mut chars = text.chars().peekable();
    std::iter::from_fn(move || {
        let ch = chars.next()?;
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            Some('\n')
        } else {
            Some(ch)
        }
    })
}
