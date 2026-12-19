//! Pure, bounded decoder for the semantic text carried by TArch text objects.
//!
//! The reference reader locates the variable length string stream from the payload end. Text,
//! obfuscated numeric fields, and property markers are interleaved in that stream. This module
//! keeps that boundary check and does not scan arbitrary bytes for plausible geometry.

#[derive(Debug, Clone, PartialEq)]
pub(super) struct DecodedText {
    pub(super) text: String,
    pub(super) position: Option<[f64; 2]>,
    pub(super) height: Option<f64>,
    /// The string and height are reference stream reads. The position offsets are verified on the
    /// supplied TCH_TEXT/TCH_MTEXT fixtures only, and are not generalized to other classes.
    pub(super) experimental_position: bool,
    pub(super) provenance: &'static str,
}

pub(super) struct DecodedElevation {
    pub(super) level: String,
    pub(super) position: [f64; 2],
    pub(super) marker_height: f64,
}

const TEXT_CLASSES: [&str; 3] = ["TCH_TEXT", "TCH_MTEXT", "TCH_DRAWINGNAME"];
const OBJECT_XOR: u16 = 0x0A;
const DATA_KEY: i32 = 0xDF;
const STREAM_SEARCH_BITS: usize = 4096;
const MAX_STREAM_STRING: usize = 2048;
const MAX_TEXT_LENGTH: usize = 400;
const Y_OFFSET_BITS: usize = 84;
const X_OFFSET_BITS: usize = 152;

struct BitReader<'a> {
    bytes: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    fn new(bytes: &'a [u8], bit: usize) -> Option<Self> {
        (bit <= bytes.len().checked_mul(8)?).then_some(Self { bytes, bit })
    }

    fn read_bits(&mut self, count: usize) -> Option<u64> {
        if count > 64 || self.bit.checked_add(count)? > self.bytes.len().checked_mul(8)? {
            return None;
        }
        let mut value = 0u64;
        for _ in 0..count {
            let byte = *self.bytes.get(self.bit / 8)?;
            value = (value << 1) | u64::from((byte >> (7 - self.bit % 8)) & 1);
            self.bit += 1;
        }
        Some(value)
    }

    fn read_bit_short(&mut self) -> Option<usize> {
        match self.read_bits(2)? {
            0 => usize::try_from(self.read_bits(16)?).ok(),
            1 => usize::try_from(self.read_bits(8)?).ok(),
            2 => Some(0),
            _ => Some(256),
        }
    }

    fn read_u16_le(&mut self) -> Option<u16> {
        let low = self.read_bits(8)? as u16;
        let high = self.read_bits(8)? as u16;
        Some(low | (high << 8))
    }

    fn read_raw_f64(&mut self) -> Option<f64> {
        let mut bytes = [0u8; 8];
        for byte in &mut bytes {
            *byte = self.read_bits(8)? as u8;
        }
        Some(f64::from_le_bytes(bytes))
    }

    fn read_string(&mut self, max_length: usize) -> Option<String> {
        let length = self.read_bit_short()?;
        if length > max_length || self.bit.checked_add(length.checked_mul(16)?)? > self.bytes.len() * 8 {
            return None;
        }
        let mut units = Vec::with_capacity(length);
        for _ in 0..length {
            units.push(self.read_u16_le()?);
        }
        String::from_utf16(&units).ok()
    }
}

fn read_f64_at(payload: &[u8], bit_offset: usize) -> Option<f64> {
    let mut reader = BitReader::new(payload, bit_offset)?;
    reader.read_raw_f64()
}

pub(super) fn decode_elevation(payload: &[u8]) -> Option<DecodedElevation> {
    let stream = find_string_stream(payload)?;
    let strings = read_stream_strings(payload, stream.start_bit, stream.end_bit)?;
    let level = strings.iter().find_map(|(_, value, _)| {
        let text = value.trim();
        (text.len() > 1 && !is_ciphertext(text) && text.parse::<f64>().is_ok()).then(|| text.to_string())
    })?;
    // ACadSharp's TchElevation reads this class-specific raw (Y, X) pair at bit 78.
    let y = read_f64_at(payload, 78)?;
    let x = read_f64_at(payload, 142)?;
    if !x.is_finite() || !y.is_finite() || x.abs() > 1.0e9 || y.abs() > 1.0e9 { return None; }
    Some(DecodedElevation { level, position: [x, y], marker_height: 300.0 })
}

/// Find the bounded variable length string stream at the payload tail.
#[derive(Clone, Copy)]
struct StringStream {
    start_bit: usize,
    end_bit: usize,
}

fn find_string_stream(payload: &[u8]) -> Option<StringStream> {
    let total_bits = payload.len().checked_mul(8)?;
    if total_bits < 64 { return None; }
    let last_end = total_bits.saturating_sub(STREAM_SEARCH_BITS).max(33);
    let first_end = total_bits.saturating_sub(1);
    for end_bit in (last_end..=first_end).rev() {
        let mut flag = BitReader::new(payload, end_bit)?;
        if flag.read_bits(1)? == 0 { continue; }
        let mut size_at = end_bit.checked_sub(16)?;
        let mut size_reader = BitReader::new(payload, size_at)?;
        let mut size = usize::from(size_reader.read_u16_le()?);
        if size & 0x8000 != 0 {
            size_at = size_at.checked_sub(16)?;
            let mut high_reader = BitReader::new(payload, size_at)?;
            let high = usize::from(high_reader.read_u16_le()?);
            size = (size & 0x7fff) | (high << 15);
        }
        // A false tail candidate may describe a stream larger than the payload.
        // Reject that candidate, not the entire backwards search.
        let Some(start_bit) = size_at.checked_sub(size) else { continue; };
        if start_bit < size_at && fills_stream(payload, start_bit, size_at) {
            return Some(StringStream { start_bit, end_bit: size_at });
        }
    }
    None
}

fn fills_stream(payload: &[u8], start_bit: usize, end_bit: usize) -> bool {
    let mut reader = match BitReader::new(payload, start_bit) { Some(v) => v, None => return false };
    let mut count = 0usize;
    while reader.bit < end_bit {
        if count >= 512 { return false; }
        let length = match reader.read_bit_short() { Some(v) if v <= MAX_STREAM_STRING => v, _ => return false };
        let Some(next) = reader.bit.checked_add(length.saturating_mul(16)) else { return false; };
        if next > end_bit { return false; }
        reader.bit = next;
        count += 1;
    }
    reader.bit == end_bit
}

fn read_stream_strings(payload: &[u8], start_bit: usize, end_bit: usize) -> Option<Vec<(usize, String, usize)>> {
    let mut reader = BitReader::new(payload, start_bit)?;
    let mut strings = Vec::new();
    while reader.bit < end_bit {
        let start = reader.bit;
        let value = reader.read_string(MAX_STREAM_STRING)?;
        if reader.bit > end_bit { return None; }
        strings.push((start, value, reader.bit));
        if strings.len() > 512 { return None; }
    }
    (reader.bit == end_bit).then_some(strings)
}

pub(super) fn decode_text(class: &str, payload: &[u8]) -> Option<DecodedText> {
    let class = class.trim().to_ascii_uppercase();
    if !TEXT_CLASSES.contains(&class.as_str()) || payload.is_empty() { return None; }
    let stream = find_string_stream(payload)?;
    let strings = read_stream_strings(payload, stream.start_bit, stream.end_bit)?;
    let (text, text_end_bit) = strings.iter().filter(|(_, value, _)| is_text_candidate(value)).max_by_key(|(_, value, _)| value.len()).map(|(_, value, end)| (value.clone(), *end))?;
    let height = read_height(payload, text_end_bit, &strings);
    let position = read_sample_position(&class, payload, stream.start_bit);
    Some(DecodedText { text, position, height, experimental_position: position.is_some(), provenance: "reference string stream; sample verified position offsets" })
}

fn read_height(payload: &[u8], value_end_bit: usize, strings: &[(usize, String, usize)]) -> Option<f64> {
    let mut reader = BitReader::new(payload, value_end_bit)?;
    let scaled = decode_tarch_cipher_number(&reader.read_string(MAX_STREAM_STRING)?)?;
    let scale = decode_tarch_cipher_number(strings.get(1)?.1.as_str())?;
    let height = scaled * scale;
    (height.is_finite() && height > 0.0).then_some(height)
}

fn read_sample_position(class: &str, payload: &[u8], stream_start_bit: usize) -> Option<[f64; 2]> {
    if class == "TCH_DRAWINGNAME" || stream_start_bit < X_OFFSET_BITS + 64 { return None; }
    let mut y_reader = BitReader::new(payload, Y_OFFSET_BITS)?;
    let y = y_reader.read_raw_f64()?;
    let mut x_reader = BitReader::new(payload, X_OFFSET_BITS)?;
    let x = x_reader.read_raw_f64()?;
    (x.is_finite() && y.is_finite() && x.abs() < 1.0e9 && y.abs() < 1.0e9).then_some([x, y])
}

fn is_ciphertext(value: &str) -> bool {
    !value.is_empty()
        && value.len() % 2 == 0
        && value.chars().all(|character| (character as u32 & 0xff) >= 0xc0)
}

fn is_text_candidate(value: &str) -> bool {
    if value.is_empty() || value.len() > MAX_TEXT_LENGTH || is_ciphertext(value) {
        return false;
    }
    if value.starts_with("TDBXDATAMAP") || value.starts_with("T20") {
        return false;
    }
    if value.starts_with('{') || value.ends_with('}') {
        return false;
    }

    value.chars().all(is_allowed_text_character)
        && value.chars().any(|character| character.is_alphanumeric())
}

fn is_allowed_text_character(character: char) -> bool {
    let code = character as u32;
    (0x20..=0x7e).contains(&code)
        || matches!(character, '\t' | '\n' | '\r' | '\u{000b}' | '\u{000c}')
        || (0x4e00..=0x9fff).contains(&code)
        || (0x3000..=0x303f).contains(&code)
        || (0xff00..=0xffef).contains(&code)
        || matches!(
            code,
            0x00b0 | 0x00d7 | 0x00b1 | 0x2011 | 0x2013 | 0x2014 | 0x2018 | 0x2019
                | 0x201c | 0x201d | 0x2026
        )
}

pub(crate) fn decode_tarch_cipher_number(value: &str) -> Option<f64> {
    if !is_ciphertext(value) {
        return None;
    }

    let mut decoded = Vec::with_capacity(value.len() / 2);
    let units: Vec<u16> = value.encode_utf16().collect();
    for pair in units.chunks_exact(2) {
        let first = i32::from(pair[0] & 0xff) - DATA_KEY;
        let second = i32::from(pair[1] & 0xff) - DATA_KEY;
        let character = (first * 26 + second) ^ i32::from(OBJECT_XOR);
        decoded.push(u16::try_from(character).ok()?);
    }
    let decoded = String::from_utf16(&decoded).ok()?;
    let numeric = if decoded.len() < 4 {
        decoded.get(1..2)?.to_owned()
    } else {
        let mut value = String::new();
        value.push(decoded.chars().nth(1)?);
        value.extend(decoded.chars().skip(3));
        value
    };
    numeric.parse::<f64>().ok()
}

pub(crate) fn tarch_stream_strings(payload: &[u8]) -> Option<Vec<String>> {
    let stream = find_string_stream(payload)?;
    read_stream_strings(payload, stream.start_bit, stream.end_bit)
        .map(|items| items.into_iter().map(|(_, value, _)| value).collect())
}

#[cfg(test)]
mod tests {
    use super::{decode_elevation, decode_text, DecodedText};

    fn fixture(hex: &[u8]) -> Vec<u8> {
        let mut output = Vec::with_capacity(hex.len() / 2);
        let mut high = None;
        for byte in hex.iter().copied().filter(|byte| !byte.is_ascii_whitespace()) {
            let value = match byte {
                b'0'..=b'9' => byte - b'0',
                b'a'..=b'f' => byte - b'a' + 10,
                b'A'..=b'F' => byte - b'A' + 10,
                _ => panic!("invalid fixture hex"),
            };
            if let Some(first) = high.take() {
                output.push((first << 4) | value);
            } else {
                high = Some(value);
            }
        }
        assert!(high.is_none(), "fixture has an odd number of hex digits");
        output
    }

    fn assert_common(result: DecodedText, text: &str, position: [f64; 2]) {
        assert_eq!(result.text, text);
        assert_eq!(result.position, Some(position));
        assert_eq!(result.height, Some(350.0));
        assert!(result.experimental_position);
        assert!(result.provenance.contains("reference string stream"));
    }

    #[test]
    fn decodes_text_fixture_semantics_and_geometry() {
        let payload = fixture(include_bytes!("tarch_fixtures/TextPayload.hex"));
        let result = decode_text("TCH_TEXT", &payload).expect("text fixture should decode");
        assert_common(
            result,
            "Wall & Window & Door",
            [39176.35072901653, 29653.191859766608],
        );
    }

    #[test]
    fn decodes_square_column_text_fixture() {
        let payload = fixture(include_bytes!("tarch_fixtures/SquareColumnFixture.hex"));
        let result = decode_text("TCH_TEXT", &payload).expect("column label should decode");
        assert_eq!(result.text, "Square Column");
        assert_eq!(result.height, Some(350.0));
        assert_eq!(result.position, Some([35975.20600635759, 29470.820844673013]));
    }

    #[test]
    fn decodes_multiline_text_without_dropping_line_breaks() {
        let payload = fixture(include_bytes!("tarch_fixtures/MTextFixture.hex"));
        let result = decode_text("TCH_MTEXT", &payload).expect("mtext fixture should decode");
        assert_eq!(
            result.text,
            "Multiline Text\r\nLine 2\r\nLine 3\r\n...\r\nLine N"
        );
        assert_eq!(result.height, Some(350.0));
    }

    #[test]
    fn decodes_drawing_name_text_fixture() {
        let payload = fixture(include_bytes!("tarch_fixtures/DrawingNameFixture.hex"));
        let result = decode_text("TCH_DRAWINGNAME", &payload).expect("drawing name should decode");
        assert_eq!(result.text, "Drawing Title");
        assert_eq!(result.height, None);
    }

    #[test]
    fn decodes_elevation_position_and_level_from_reference_fixture() {
        let payload = fixture(include_bytes!("tarch_fixtures/ElevationMarkerFixture.hex"));
        let result = decode_elevation(&payload).expect("elevation marker should decode");
        assert_eq!(result.level, "22.66669");
        assert!((result.position[0] - 41471.871569).abs() < 1e-6);
        assert!((result.position[1] - 8369.730534).abs() < 1e-6);
        assert_eq!(result.marker_height, 300.0);
    }

    #[test]
    fn rejects_unsupported_classes_and_truncated_payloads() {
        assert!(decode_text("TCH_WALL", &[0; 32]).is_none());
        assert!(decode_text("TCH_TEXT", &[0; 8]).is_none());
        let payload = fixture(include_bytes!("tarch_fixtures/TextPayload.hex"));
        assert!(decode_text(" TCH_TEXT ", &payload).is_some());
        assert!(decode_text("tch_text", &payload).is_some());
    }
}
