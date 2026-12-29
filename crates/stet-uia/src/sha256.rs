//! SHA-256 via RustCrypto sha2; existing byte and wire representations are retained.

use sha2::Digest;

#[derive(Default)]
pub struct Sha256(sha2::Sha256);

impl Sha256 {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }
    pub fn finish(self) -> [u8; 32] {
        self.0.finalize().into()
    }
}

/// One-shot digest (FIPS 180-4 §6.2).
pub fn digest(data: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finish()
}

/// Lowercase hex, 64 characters; the wire form of `expected_sha256`.
pub fn to_hex(digest: [u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Parses a 64-character hex digest; a short, long or non-hex value is rejected
/// rather than padded or truncated.
pub fn parse_hex32(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 {
        return None;
    }
    let bytes = text.as_bytes();
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = hex_digit(bytes[i * 2])?;
        let lo = hex_digit(bytes[i * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn hex_digit(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Published FIPS 180-4 example digests for SHA-256.
    const ABC: &str = "abc";
    const LONG: &str = "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";

    fn hex(data: &[u8]) -> String {
        to_hex(digest(data))
    }

    #[test]
    fn empty_string_matches_the_published_digest() {
        assert_eq!(
            hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn abc_matches_the_published_digest() {
        assert_eq!(
            hex(ABC.as_bytes()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn fifty_six_byte_message_matches_the_published_digest() {
        // 56 bytes: the padding does not fit in the current block, exercising the
        // extra-block path.
        assert_eq!(
            hex(LONG.as_bytes()),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn million_a_matches_the_published_digest() {
        let mut hasher = Sha256::new();
        let chunk = [b'a'; 1000];
        for _ in 0..1000 {
            hasher.update(&chunk);
        }
        assert_eq!(
            to_hex(hasher.finish()),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn streaming_matches_one_shot_at_block_boundaries() {
        let data: Vec<u8> = (0..200u32).map(|i| (i % 251) as u8).collect();
        for split in [0usize, 1, 55, 56, 63, 64, 65, 127, 128, 199, 200] {
            let mut hasher = Sha256::new();
            hasher.update(&data[..split]);
            hasher.update(&data[split..]);
            assert_eq!(hasher.finish(), digest(&data), "split at {split}");
        }
    }

    #[test]
    fn hex_round_trip_and_rejection() {
        let digest = digest(b"Hello world");
        let text = to_hex(digest);
        assert_eq!(text.len(), 64);
        assert_eq!(parse_hex32(&text), Some(digest));
        assert_eq!(parse_hex32(&text.to_uppercase()), Some(digest));
        assert_eq!(parse_hex32(&text[..63]), None);
        assert_eq!(parse_hex32(&format!("{text}0")), None);
        assert_eq!(
            parse_hex32("zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"),
            None
        );
        assert_eq!(parse_hex32(""), None);
    }
}
