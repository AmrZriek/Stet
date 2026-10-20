//! Raw DEFLATE (RFC 1951) decoding with a hard output cap.
//!
//! The extractor never trusts the sizes an archive declares, so this module
//! decodes incrementally and refuses to produce one byte more than the caller
//! allows. It decodes a bare deflate stream: no zlib header, no checksum and no
//! validation of trailing bytes. Framing and integrity belong to the caller.
//!
//! Test vectors were produced with .NET's `System.IO.Compression.DeflateStream`
//! (raw deflate, no wrapper) so the tests need no dependency and no network.

use std::fmt;

/// Why a deflate stream could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InflateError {
    /// The input ended before the final block completed.
    Truncated,
    /// The stream is structurally invalid; the message names the rule.
    Malformed(&'static str),
    /// Decoding would have produced more bytes than the caller's cap.
    OutputOverflow,
    /// The caller cancelled decoding; no complete output is returned.
    Cancelled,
}

impl fmt::Display for InflateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => f.write_str("deflate stream ended before its final block"),
            Self::Malformed(reason) => write!(f, "malformed deflate stream: {reason}"),
            Self::OutputOverflow => f.write_str("deflate stream exceeds the output cap"),
            Self::Cancelled => f.write_str("deflate decoding cancelled"),
        }
    }
}

impl std::error::Error for InflateError {}

/// Result of decoding one raw deflate stream.
#[derive(Debug)]
pub struct Inflated {
    /// Decoded bytes, never longer than the cap the caller passed.
    pub output: Vec<u8>,
    /// Input bytes actually read; a final partial byte counts as read.
    pub input_consumed: usize,
    /// True only when the stream's final block completed.
    pub finished: bool,
}

/// Decode one raw deflate stream, refusing to produce more than `max_output` bytes.
///
/// Returns [`InflateError::OutputOverflow`] the moment the stream would exceed the
/// cap; it never truncates and reports success.
pub fn inflate_bounded(input: &[u8], max_output: usize) -> Result<Inflated, InflateError> {
    inflate_bounded_cancelable(input, max_output, &|| false)
}

/// Bounded decoding with cancellation between blocks and at most 1024 Huffman
/// symbols apart. Existing size and malformed-stream checks remain unchanged.
pub fn inflate_bounded_cancelable(
    input: &[u8],
    max_output: usize,
    cancelled: &dyn Fn() -> bool,
) -> Result<Inflated, InflateError> {
    let mut reader = BitReader::new(input);
    let mut output: Vec<u8> = Vec::new();
    loop {
        if cancelled() {
            return Err(InflateError::Cancelled);
        }
        let last = reader.bits(1)? != 0;
        let kind = reader.bits(2)?;
        match kind {
            0 => inflate_stored(&mut reader, &mut output, max_output)?,
            1 => inflate_huffman(
                &mut reader,
                &mut output,
                max_output,
                &TableRef::Fixed,
                cancelled,
            )?,
            2 => {
                let dynamic = Box::new(read_dynamic_table(&mut reader)?);
                inflate_huffman(
                    &mut reader,
                    &mut output,
                    max_output,
                    &TableRef::Dynamic(dynamic),
                    cancelled,
                )?;
            }
            _ => return Err(InflateError::Malformed("reserved block type")),
        }
        if last {
            return Ok(Inflated {
                output,
                input_consumed: reader.consumed(),
                finished: true,
            });
        }
    }
}

/// Grow `output` by one byte, honouring the cap exactly.
fn push(output: &mut Vec<u8>, byte: u8, max_output: usize) -> Result<(), InflateError> {
    if output.len() >= max_output {
        return Err(InflateError::OutputOverflow);
    }
    output.push(byte);
    Ok(())
}

fn inflate_stored(
    reader: &mut BitReader<'_>,
    output: &mut Vec<u8>,
    max_output: usize,
) -> Result<(), InflateError> {
    reader.align_to_byte();
    let len = reader.u16_le()? as usize;
    let nlen = reader.u16_le()?;
    if (len as u16) != !nlen {
        return Err(InflateError::Malformed("stored block length check failed"));
    }
    if max_output - output.len() < len {
        return Err(InflateError::OutputOverflow);
    }
    let bytes = reader.take(len)?;
    output.extend_from_slice(bytes);
    Ok(())
}

fn inflate_huffman(
    reader: &mut BitReader<'_>,
    output: &mut Vec<u8>,
    max_output: usize,
    table: &TableRef,
    cancelled: &dyn Fn() -> bool,
) -> Result<(), InflateError> {
    let mut symbols = 0_u16;
    loop {
        if symbols & 1023 == 0 && cancelled() {
            return Err(InflateError::Cancelled);
        }
        symbols = symbols.wrapping_add(1);
        let symbol = table.literal().decode(reader)?;
        match symbol {
            0..=255 => push(output, symbol as u8, max_output)?,
            256 => return Ok(()),
            257..=285 => {
                let idx = (symbol - 257) as usize;
                let length =
                    LENGTH_BASE[idx] as usize + reader.bits(LENGTH_EXTRA[idx] as u32)? as usize;
                let dist_symbol = table.distance().decode(reader)? as usize;
                if dist_symbol > 29 {
                    return Err(InflateError::Malformed("invalid distance symbol"));
                }
                let distance = DISTANCE_BASE[dist_symbol] as usize
                    + reader.bits(DISTANCE_EXTRA[dist_symbol] as u32)? as usize;
                if distance == 0 || distance > output.len() {
                    return Err(InflateError::Malformed(
                        "distance before the start of output",
                    ));
                }
                // Refuse the whole run before copying it, so a bomb is never allocated.
                if max_output - output.len() < length {
                    return Err(InflateError::OutputOverflow);
                }
                let start = output.len() - distance;
                for offset in 0..length {
                    let byte = output[start + offset];
                    output.push(byte);
                }
            }
            _ => return Err(InflateError::Malformed("reserved length symbol")),
        }
    }
}

const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DISTANCE_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DISTANCE_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CODE_LENGTH_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Canonical Huffman decoder built from a code-length vector.
struct Huffman {
    counts: [u16; 16],
    first_code: [u16; 16],
    first_symbol: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn from_lengths(lengths: &[u8]) -> Result<Self, InflateError> {
        let mut counts = [0u16; 16];
        for &len in lengths {
            if len > 15 {
                return Err(InflateError::Malformed("code length exceeds 15 bits"));
            }
            counts[len as usize] += 1;
        }
        counts[0] = 0;
        let used: u32 = (1..16).map(|len| counts[len] as u32).sum();
        if used == 0 {
            return Err(InflateError::Malformed("empty Huffman code"));
        }
        let mut left: i32 = 1;
        for count in counts.iter().skip(1) {
            left = (left << 1) - *count as i32;
            if left < 0 {
                return Err(InflateError::Malformed("over-subscribed Huffman code"));
            }
        }

        let mut first_code = [0u16; 16];
        let mut first_symbol = [0u16; 16];
        let mut code: u16 = 0;
        let mut index: u16 = 0;
        for len in 1..16 {
            code = (code + counts[len - 1]) << 1;
            first_code[len] = code;
            first_symbol[len] = index;
            index += counts[len];
        }
        let mut symbols = vec![0u16; used as usize];
        let mut next = [0u16; 16];
        for (symbol, &len) in lengths.iter().enumerate() {
            if len != 0 {
                let slot = (first_symbol[len as usize] + next[len as usize]) as usize;
                symbols[slot] = symbol as u16;
                next[len as usize] += 1;
            }
        }
        Ok(Self {
            counts,
            first_code,
            first_symbol,
            symbols,
        })
    }

    fn decode(&self, reader: &mut BitReader<'_>) -> Result<u16, InflateError> {
        let mut code: u16 = 0;
        for len in 1..16 {
            code = (code << 1) | reader.bits(1)? as u16;
            if self.counts[len] == 0 {
                continue;
            }
            let offset = code.wrapping_sub(self.first_code[len]);
            if code >= self.first_code[len] && offset < self.counts[len] {
                return Ok(self.symbols[(self.first_symbol[len] + offset) as usize]);
            }
        }
        Err(InflateError::Malformed("no Huffman code matched"))
    }
}

/// Decoding tables selected for one block.
enum TableRef {
    Fixed,
    Dynamic(Box<DynamicTable>),
}

impl TableRef {
    fn literal(&self) -> &Huffman {
        match self {
            Self::Fixed => &FIXED_TABLE.literal,
            Self::Dynamic(table) => &table.literal,
        }
    }

    fn distance(&self) -> &Huffman {
        match self {
            Self::Fixed => &FIXED_TABLE.distance,
            Self::Dynamic(table) => &table.distance,
        }
    }
}

struct FixedTable {
    literal: Huffman,
    distance: Huffman,
}

/// The fixed Huffman tables from RFC 1951 §3.2.6.
static FIXED_TABLE: std::sync::LazyLock<FixedTable> = std::sync::LazyLock::new(|| {
    let mut literal = [0u8; 288];
    for (symbol, slot) in literal.iter_mut().enumerate() {
        *slot = match symbol {
            0..=143 => 8,
            144..=255 => 9,
            256..=279 => 7,
            _ => 8,
        };
    }
    let distance = [5u8; 30];
    FixedTable {
        literal: Huffman::from_lengths(&literal).expect("fixed literal table is well formed"),
        distance: Huffman::from_lengths(&distance).expect("fixed distance table is well formed"),
    }
});

/// Literal/length and distance tables of one dynamic block.
struct DynamicTable {
    literal: Huffman,
    distance: Huffman,
}

fn read_dynamic_table(reader: &mut BitReader<'_>) -> Result<DynamicTable, InflateError> {
    let hlit = reader.bits(5)? as usize + 257;
    let hdist = reader.bits(5)? as usize + 1;
    let hclen = reader.bits(4)? as usize + 4;
    if hlit > 286 || hdist > 30 {
        return Err(InflateError::Malformed(
            "too many length or distance symbols",
        ));
    }

    let mut code_lengths = [0u8; 19];
    for &slot in CODE_LENGTH_ORDER.iter().take(hclen) {
        code_lengths[slot] = reader.bits(3)? as u8;
    }
    let code_table = Huffman::from_lengths(&code_lengths)?;

    let total = hlit + hdist;
    let mut lengths = vec![0u8; total];
    let mut index = 0;
    while index < total {
        let symbol = code_table.decode(reader)?;
        match symbol {
            0..=15 => {
                lengths[index] = symbol as u8;
                index += 1;
            }
            16 => {
                if index == 0 {
                    return Err(InflateError::Malformed("repeat with no previous length"));
                }
                let previous = lengths[index - 1];
                let repeat = 3 + reader.bits(2)? as usize;
                if index + repeat > total {
                    return Err(InflateError::Malformed("length repeat runs past the table"));
                }
                for _ in 0..repeat {
                    lengths[index] = previous;
                    index += 1;
                }
            }
            17 | 18 => {
                let repeat = if symbol == 17 {
                    3 + reader.bits(3)? as usize
                } else {
                    11 + reader.bits(7)? as usize
                };
                if index + repeat > total {
                    return Err(InflateError::Malformed("length repeat runs past the table"));
                }
                index += repeat;
            }
            _ => return Err(InflateError::Malformed("invalid code-length symbol")),
        }
    }
    if lengths[256] == 0 {
        return Err(InflateError::Malformed("missing end-of-block code"));
    }
    Ok(DynamicTable {
        literal: Huffman::from_lengths(&lengths[..hlit])?,
        distance: Huffman::from_lengths(&lengths[hlit..])?,
    })
}

/// Bit-level reader over the raw deflate stream.
struct BitReader<'a> {
    data: &'a [u8],
    /// Index of the next byte to load.
    byte: usize,
    /// Bits loaded but not yet consumed, least significant bit first.
    held: u32,
    /// Number of valid bits in `held`.
    held_len: u32,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte: 0,
            held: 0,
            held_len: 0,
        }
    }

    fn bits(&mut self, want: u32) -> Result<u32, InflateError> {
        while self.held_len < want {
            let Some(&next) = self.data.get(self.byte) else {
                return Err(InflateError::Truncated);
            };
            self.held |= (next as u32) << self.held_len;
            self.held_len += 8;
            self.byte += 1;
        }
        let value = self.held & ((1u32 << want) - 1);
        self.held >>= want;
        self.held_len -= want;
        Ok(value)
    }

    fn align_to_byte(&mut self) {
        let drop = self.held_len % 8;
        self.held >>= drop;
        self.held_len -= drop;
    }

    fn u16_le(&mut self) -> Result<u16, InflateError> {
        let lo = self.bits(8)?;
        let hi = self.bits(8)?;
        Ok((hi << 8 | lo) as u16)
    }

    /// Take `count` whole bytes; only valid directly after [`Self::align_to_byte`].
    fn take(&mut self, count: usize) -> Result<&'a [u8], InflateError> {
        let start = self.byte - (self.held_len / 8) as usize;
        self.held = 0;
        self.held_len = 0;
        let end = start + count;
        if end > self.data.len() {
            return Err(InflateError::Truncated);
        }
        self.byte = end;
        Ok(&self.data[start..end])
    }

    fn consumed(&self) -> usize {
        self.byte
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Decode a hex fixture into bytes.
    fn hex(text: &str) -> Vec<u8> {
        let compact: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        assert_eq!(compact.len() % 2, 0, "hex fixture has an odd digit count");
        let digit = |b: u8| match b {
            b'0'..=b'9' => b - b'0',
            b'a'..=b'f' => b - b'a' + 10,
            b'A'..=b'F' => b - b'A' + 10,
            _ => panic!("invalid hex digit"),
        };
        compact
            .chunks(2)
            .map(|pair| (digit(pair[0]) << 4) | digit(pair[1]))
            .collect()
    }

    /// Plaintext behind [`PROSE_DEFLATED`]: 450 bytes, three sentences repeated.
    const PROSE: &str = "The staged update is verified before the version pointer moves, and the previous version directory stays on disk so a failed switch can return to it. \
        The staged update is verified before the version pointer moves, and the previous version directory stays on disk so a failed switch can return to it. \
        The staged update is verified before the version pointer moves, and the previous version directory stays on disk so a failed switch can return to it. ";

    /// .NET `DeflateStream` (Compress mode) over an empty input.
    const EMPTY: &str = "0300";
    /// .NET `DeflateStream` over "Stet staging smoke test." (24 bytes, 26 deflated).
    const SHORT: &str = "0b2e492d51282e494ccfcc4b5728cecdcf4e5528492d2ed10300";
    /// .NET `DeflateStream` over [`PROSE`] (450 bytes, 116 deflated).
    const PROSE_DEFLATED: &str = "ed90c10d023110035b7101886aae819038640564a3dd4dd0758fee1ebc2980efd81a59de1ae191ee2c98a3a420c4b168528505375635221a0fe6a21d43a5070d2f5df40b522f673c8c4b74fab757c498436d3ff4bbe344fe802b126a92270bfc2d911b72ea30c6b48e50485cb1fd57c9af5f7d00";
    /// .NET `DeflateStream` over 485 bytes of prose repeated five times (88 deflated):
    /// the bomb vector, because its compression ratio is far past any sane limit.
    const PROSE_BOMB: &str = "ed90c109c3400c045bd90a528d1b90b9b52d88a543d21da4fb903c5c831ffeee0c0cec721059b2b361f42645686232745336acdc3c883af8db52ddd05dad18387d3221d6feb407a7fac84bcb924f228699ac6fbeb03c1dbdf36f5f";
    /// .NET `DeflateStream` over "stet" repeated 1024 times (4096 bytes, 43 deflated).
    const REPETITION_DEFLATED: &str =
        "edd2310d00000cc330b443d0f257794c3e4220727a8d3c60800106186080010618608001061860a09f1f0c";

    /// Plaintext behind [`PROSE_BOMB`].
    const BOMB_TEXT: &str = "The staged update is verified before the version pointer moves and the previous version stays runnable. \
        The staged update is verified before the version pointer moves and the previous version stays runnable. \
        The staged update is verified before the version pointer moves and the previous version stays runnable. \
        The staged update is verified before the version pointer moves and the previous version stays runnable. \
        The staged update is verified before the version pointer moves and the previous version stays runnable. ";

    const SHORT_TEXT: &[u8] = b"Stet staging smoke test.";

    #[test]
    fn empty_stream_decodes_to_nothing() {
        let inflated = inflate_bounded(&hex(EMPTY), 0).expect("empty stream decodes");
        assert!(inflated.output.is_empty());
        assert!(inflated.finished);
    }

    #[test]
    fn cancellation_inside_a_compressed_block_does_not_return_partial_success() {
        let calls = std::cell::Cell::new(0);
        let result = inflate_bounded_cancelable(&hex(PROSE_DEFLATED), PROSE.len(), &|| {
            let call = calls.get();
            calls.set(call + 1);
            call > 0
        });
        assert_eq!(result.unwrap_err(), InflateError::Cancelled);
        assert_eq!(
            inflate_bounded_cancelable(&hex(PROSE_DEFLATED), PROSE.len(), &|| false)
                .unwrap()
                .output,
            PROSE.as_bytes()
        );
    }

    #[test]
    fn short_text_round_trips() {
        let inflated =
            inflate_bounded(&hex(SHORT), SHORT_TEXT.len()).expect("short stream decodes");
        assert_eq!(inflated.output, SHORT_TEXT);
        assert!(inflated.finished);
        assert_eq!(inflated.input_consumed, 26);
    }

    #[test]
    fn dynamic_huffman_prose_round_trips() {
        assert_eq!(PROSE.len(), 450);
        let inflated = inflate_bounded(&hex(PROSE_DEFLATED), PROSE.len()).expect("prose decodes");
        assert_eq!(inflated.output, PROSE.as_bytes());
        assert!(inflated.finished);
        assert!(inflated.input_consumed <= 116);
    }

    #[test]
    fn repetitive_payload_round_trips() {
        let inflated =
            inflate_bounded(&hex(REPETITION_DEFLATED), 4096).expect("repetition decodes");
        assert_eq!(inflated.output, "stet".repeat(1024).as_bytes());
        assert!(inflated.finished);
    }

    #[test]
    fn repetitive_payload_over_the_cap_is_refused_not_truncated() {
        let error =
            inflate_bounded(&hex(REPETITION_DEFLATED), 4095).expect_err("cap must be enforced");
        assert_eq!(error, InflateError::OutputOverflow);
    }

    #[test]
    fn compression_bomb_over_a_small_cap_is_refused() {
        let stream = hex(PROSE_BOMB);
        assert_eq!(stream.len(), 91, "the bomb fixture is 91 deflated bytes");
        // The cap sits below the payload size even though the input is 91 bytes.
        let error = inflate_bounded(&stream, 100).expect_err("bomb must be refused");
        assert_eq!(error, InflateError::OutputOverflow);
    }

    #[test]
    fn compression_bomb_under_its_cap_round_trips() {
        let expected = BOMB_TEXT.as_bytes();
        assert_eq!(expected.len(), 520);
        let inflated =
            inflate_bounded(&hex(PROSE_BOMB), expected.len()).expect("bomb decodes under its cap");
        assert_eq!(inflated.output, expected);
        assert!(inflated.finished);
    }

    #[test]
    fn zero_cap_refuses_a_non_empty_stream() {
        let error = inflate_bounded(&hex(SHORT), 0).expect_err("zero cap refuses output");
        assert_eq!(error, InflateError::OutputOverflow);
    }

    #[test]
    fn truncated_streams_never_report_success() {
        let stream = hex(PROSE_DEFLATED);
        for keep in [0usize, 1, 2, stream.len() / 2, stream.len() - 1] {
            match inflate_bounded(&stream[..keep], PROSE.len()) {
                Err(InflateError::Truncated | InflateError::Malformed(_)) => {}
                other => panic!("truncation at {keep} bytes returned {other:?}"),
            }
        }
        assert_eq!(
            inflate_bounded(&[], 64).expect_err("empty input is truncated"),
            InflateError::Truncated
        );
    }

    #[test]
    fn stored_blocks_advance_before_the_next_block() {
        // RFC 1951 stored blocks, followed by another stored block or the
        // independently compressed SHORT vector. No compressor is needed at runtime.
        let first = hex("000300fcff616263"); // nonfinal stored "abc"
        let final_stored = hex("010200fdff6465"); // final stored "de"
        let cases = [
            (hex("010300fcff616263"), b"abc".to_vec()),
            ([first.clone(), final_stored].concat(), b"abcde".to_vec()),
            (
                [first, hex(SHORT)].concat(),
                [b"abc".as_slice(), SHORT_TEXT].concat(),
            ),
        ];
        for (stream, expected) in cases {
            let inflated = inflate_bounded(&stream, expected.len()).unwrap();
            assert_eq!(inflated.output, expected);
            assert_eq!(inflated.input_consumed, stream.len());
            assert!(inflated.finished);
            assert_eq!(
                inflate_bounded(&stream, expected.len() - 1).unwrap_err(),
                InflateError::OutputOverflow
            );
            assert!(inflate_bounded(&stream[..stream.len() - 1], expected.len()).is_err());
        }
    }

    #[test]
    fn stored_block_with_bad_length_check_is_malformed() {
        // BFINAL=1, BTYPE=00, LEN=0x0001, NLEN=0x0000 (must be 0xFFFE).
        let bytes = [0x01, 0x01, 0x00, 0x00, 0x00, 0x41];
        assert_eq!(
            inflate_bounded(&bytes, 64).expect_err("bad stored length"),
            InflateError::Malformed("stored block length check failed")
        );
    }

    #[test]
    fn stored_block_checks_the_cap_before_copying() {
        // BFINAL=1, BTYPE=00, LEN=4, NLEN=0xFFFB, then four bytes.
        let bytes = [0x01, 0x04, 0x00, 0xfb, 0xff, b'a', b'b', b'c', b'd'];
        assert_eq!(
            inflate_bounded(&bytes, 3).expect_err("stored block exceeds the cap"),
            InflateError::OutputOverflow
        );
        let inflated = inflate_bounded(&bytes, 4).expect("stored block decodes");
        assert_eq!(inflated.output, b"abcd");
    }

    #[test]
    fn stored_block_truncated_in_its_payload_is_refused() {
        // LEN=4, NLEN=0xFFFB, but only two payload bytes present.
        let bytes = [0x01, 0x04, 0x00, 0xfb, 0xff, b'a', b'b'];
        assert_eq!(
            inflate_bounded(&bytes, 64).expect_err("payload is short"),
            InflateError::Truncated
        );
    }

    #[test]
    fn reserved_block_type_is_malformed() {
        // BFINAL=1, BTYPE=11.
        let bytes = [0b0000_0111u8];
        assert_eq!(
            inflate_bounded(&bytes, 64).expect_err("reserved block type"),
            InflateError::Malformed("reserved block type")
        );
    }

    #[test]
    fn distance_before_any_output_is_malformed() {
        // Fixed-Huffman byte codes are 8 bits, MSB first; the shipped literal byte 0
        // therefore ends with the code `00110000`. Feeding those bits makes the
        // decoder emit that byte, leaving no output for a backwards match.
        let mut writer = BitWriter::default();
        writer.push(1, 1); // BFINAL = 1
        writer.push(0b01, 2); // BTYPE = fixed Huffman
        writer.push(0b0011_0000, 8); // literal byte 0
        writer.push(0b000_0001, 7); // symbol 257: length 3, no extra bits
        writer.push(0, 5); // fixed distance code 0: distance 1
        assert_eq!(
            inflate_bounded(&writer.bytes(), 64).expect_err("distance before output"),
            InflateError::Malformed("distance before the start of output")
        );
    }

    /// Little-endian bit writer used to craft malformed streams by hand.
    #[derive(Default)]
    struct BitWriter {
        bits: Vec<u8>,
    }

    impl BitWriter {
        fn push(&mut self, value: u32, count: u32) {
            for bit in 0..count {
                self.bits.push(((value >> bit) & 1) as u8);
            }
        }

        fn bytes(&self) -> Vec<u8> {
            let mut out = vec![0u8; self.bits.len().div_ceil(8)];
            for (index, bit) in self.bits.iter().enumerate() {
                out[index / 8] |= bit << (index % 8);
            }
            out
        }
    }
}
