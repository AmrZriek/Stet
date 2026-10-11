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

/// One-shot digest of a byte slice.
pub fn digest(bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hasher.finish()
}

/// Lowercase hex encoding (used for every fingerprint in evidence).
pub fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Lowercase hex SHA-256 of a UTF-8 string (the format stored in tokens).
pub fn hex_digest_str(text: &str) -> String {
    hex(&digest(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vectors() {
        // FIPS 180-4 / RFC 6234 published test vectors.
        assert_eq!(
            hex_digest_str(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex_digest_str("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex_digest_str("abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // Vector independently computed with .NET SHA256 over UTF-8 bytes.
        assert_eq!(
            hex_digest_str("مرحبا بالعالم hello"),
            "d697ab6db8f09eee51745b99f49d3910c28e7cf4537bb3f00e7aeb4cf196eec6"
        );
    }

    #[test]
    fn million_a_vector() {
        let mut hasher = Sha256::new();
        let chunk = vec![b'a'; 1000];
        for _ in 0..1000 {
            hasher.update(&chunk);
        }
        assert_eq!(
            hex(&hasher.finish()),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn streaming_matches_one_shot_across_block_boundaries() {
        let data: Vec<u8> = (0..200u32).map(|i| (i * 37 % 251) as u8).collect();
        let one_shot = hex(&digest(&data));
        for split in [0usize, 1, 55, 56, 63, 64, 65, 119, 120, 199] {
            let mut hasher = Sha256::new();
            hasher.update(&data[..split]);
            hasher.update(&data[split..]);
            assert_eq!(hex(&hasher.finish()), one_shot, "split at {split}");
        }
    }

    #[test]
    fn hex_encoding_is_lowercase_padded() {
        assert_eq!(hex(&[0x00, 0x0f, 0x10, 0xff]), "000f10ff");
    }
}
