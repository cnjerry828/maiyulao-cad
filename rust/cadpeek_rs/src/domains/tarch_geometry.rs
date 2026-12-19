//! Independently testable, bounded TCH_DIMENSION2 decoder.
//!
//! This ports the ACadSharp TchDimension2 field order only. Numeric fields in the
//! TArch string stream are cipher strings; the anchor is the class-specific inline
//! bit-double position at bit offset 110. The decoder preserves the source class
//! and provenance and refuses malformed counts or non-finite values.

#[derive(Debug, Clone, PartialEq)]
pub struct Dimension2 {
    pub anchor: [f64; 3],
    pub direction: f64,
    pub dimension_line_offset: f64,
    pub segments: Vec<f64>,
    pub is_angular: bool,
    pub dimension_arc_radius: Option<f64>,
    pub provenance: &'static str,
}

const ANCHOR_OFFSET: usize = 110;
const ANGULAR_FLAG: i64 = 0x10;
const MAX_SEGMENTS: usize = 64;
const OBJECT_XOR: i32 = 0x0a;
const DATA_KEY: i32 = 0xdf;
const MAX_STRING: usize = 2048;

struct Bits<'a> { bytes: &'a [u8], bit: usize }
impl<'a> Bits<'a> {
    fn new(bytes: &'a [u8], bit: usize) -> Option<Self> {
        (bit <= bytes.len().checked_mul(8)?).then_some(Self { bytes, bit })
    }
    fn read(&mut self, n: usize) -> Option<u64> {
        if n > 64 || self.bit.checked_add(n)? > self.bytes.len().checked_mul(8)? { return None; }
        let mut value = 0u64;
        for _ in 0..n {
            value = (value << 1) | u64::from((self.bytes[self.bit / 8] >> (7 - self.bit % 8)) & 1);
            self.bit += 1;
        }
        Some(value)
    }
    fn short(&mut self) -> Option<usize> {
        match self.read(2)? { 0 => usize::try_from(self.read(16)?).ok(), 1 => usize::try_from(self.read(8)?).ok(), 2 => Some(0), _ => Some(256) }
    }
    fn u16le(&mut self) -> Option<u16> {
        Some(self.read(8)? as u16 | ((self.read(8)? as u16) << 8))
    }
    fn raw_f64(&mut self) -> Option<f64> {
        let mut a = [0u8; 8];
        for x in &mut a { *x = self.read(8)? as u8; }
        Some(f64::from_le_bytes(a))
    }
    fn bit_double(&mut self) -> Option<f64> {
        match self.read(2)? { 0 => self.raw_f64(), 1 => Some(1.0), _ => Some(0.0) }
    }
    fn utf16_units(&mut self, max: usize) -> Option<Vec<u16>> {
        let n = self.short()?;
        if n > max || self.bit.checked_add(n.checked_mul(16)?)? > self.bytes.len() * 8 { return None; }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n { out.push(self.u16le()?); }
        Some(out)
    }
}

fn fills_stream(payload: &[u8], start: usize, end: usize) -> bool {
    let Some(mut r) = Bits::new(payload, start) else { return false };
    let mut count = 0;
    while r.bit < end {
        if count >= 512 { return false; }
        let Some(n) = r.short() else { return false };
        if n > MAX_STRING { return false; }
        let Some(next) = r.bit.checked_add(n.saturating_mul(16)) else { return false };
        if next > end { return false; }
        r.bit = next;
        count += 1;
    }
    r.bit == end
}

fn find_string_stream(payload: &[u8]) -> Option<(usize, usize)> {
    let total = payload.len().checked_mul(8)?;
    if total < 64 { return None; }
    let first = total.saturating_sub(1);
    let last = total.saturating_sub(4096).max(33);
    for end in (last..=first).rev() {
        if Bits::new(payload, end)?.read_only_one() != Some(1) { continue; }
        let mut size_at = end.checked_sub(16)?;
        let mut sr = Bits::new(payload, size_at)?;
        let mut size = usize::from(sr.u16le()?);
        if size & 0x8000 != 0 {
            size_at = size_at.checked_sub(16)?;
            let mut hi = Bits::new(payload, size_at)?;
            size = (size & 0x7fff) | (usize::from(hi.u16le()?) << 15);
        }
        let Some(start) = size_at.checked_sub(size) else { continue };
        if start < size_at && fills_stream(payload, start, size_at) { return Some((start, size_at)); }
    }
    None
}

trait ReadOne { fn read_only_one(&self) -> Option<u64>; }
impl<'a> ReadOne for Bits<'a> {
    fn read_only_one(&self) -> Option<u64> {
        let mut copy = Bits { bytes: self.bytes, bit: self.bit };
        copy.read(1)
    }
}

fn cipher_number(units: &[u16]) -> Option<f64> {
    if units.is_empty() || units.len() % 2 != 0 || !units.iter().all(|u| (*u & 0xff) >= 0xc0) { return None; }
    let mut decoded = Vec::with_capacity(units.len() / 2);
    for pair in units.chunks_exact(2) {
        let first = i32::from(pair[0] & 0xff) - DATA_KEY;
        let second = i32::from(pair[1] & 0xff) - DATA_KEY;
        decoded.push(((first * 26 + second) ^ OBJECT_XOR) as u8 as char);
    }
    let mut text = String::new();
    if decoded.len() < 4 { text.push(*decoded.get(1)?); }
    else { text.push(decoded[1]); text.extend(decoded.iter().skip(3)); }
    let value = text.parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}

fn read_number(r: &mut Bits<'_>) -> Option<f64> { cipher_number(&r.utf16_units(MAX_STRING)?) }

/// Decode one `TCH_DIMENSION2` payload. Returns `None` when the bounded stream,
/// inline anchor, or class field sequence is invalid.
pub fn decode_tch_dimension2(payload: &[u8]) -> Option<Dimension2> {
    let (start, end) = find_string_stream(payload)?;
    let mut anchor_reader = Bits::new(payload, ANCHOR_OFFSET)?;
    // TchFieldMap.ReadInlinePosition reads three variable-width bit doubles in Y,Z,X
    // order, then returns XYZ(third, first, second).
    let first = anchor_reader.bit_double()?;
    let second = anchor_reader.bit_double()?;
    let third = anchor_reader.bit_double()?;
    let (x, y, z) = (third, first, second);
    if ![x, y, z].iter().all(|v| v.is_finite() && v.abs() < 1.0e9) { return None; }

    let mut strings = Vec::new();
    let mut sr = Bits::new(payload, start)?;
    while sr.bit < end {
        let units = sr.utf16_units(MAX_STRING)?;
        strings.push(units);
        if strings.len() > 512 { return None; }
    }
    if sr.bit != end || strings.len() < 10 { return None; }
    // The first streamed string is the object identifier. The drawing scale is
    // the second base-class string; the dimension class begins after nine
    // complete streamed strings and reads its own values in order.
    let scale = cipher_number(&strings[1])?;
    if scale <= 0.0 { return None; }

    let mut r = Bits::new(payload, start)?;
    for _ in 0..9 { r.utf16_units(MAX_STRING)?; }
    let direction = read_number(&mut r)?;
    let dimension_line_offset = read_number(&mut r)? * scale;
    let count_value = read_number(&mut r)?;
    if count_value < 1.0 || count_value > MAX_SEGMENTS as f64 || count_value.fract() != 0.0 { return None; }
    let mut segments = Vec::with_capacity(count_value as usize);
    for _ in 0..count_value as usize { segments.push(read_number(&mut r)?); }
    let flags = read_number(&mut r)?;
    let is_angular = (flags as i64 & ANGULAR_FLAG) != 0;
    let radius = if is_angular { Some(read_number(&mut r)?) } else { None };
    if let Some(radius) = radius { if radius <= 0.0 { return None; } }
    if is_angular && segments.len() != 1 { return None; }
    Some(Dimension2 { anchor: [x, y, z], direction, dimension_line_offset, segments, is_angular, dimension_arc_radius: radius, provenance: "ACadSharp TchDimension2 field order; bounded fixture verified" })
}


/// A bounded open path decoded from classes handled by ACadSharp's `TchPath`.
#[derive(Debug, Clone, PartialEq)]
pub struct TarchPath {
    pub points: Vec<[f64; 2]>,
    pub provenance: &'static str,
}

const PATH_MIN_COORDINATE: f64 = 100.0;
const PATH_MAX_COORDINATE: f64 = 1.0e7;

fn path_raw_f64_at(bytes: &[u8], bit: usize) -> Option<f64> {
    if bit.checked_add(64)? > bytes.len().checked_mul(8)? { return None; }
    let mut raw = [0u8; 8];
    for (i, out) in raw.iter_mut().enumerate() {
        let mut value = 0u8;
        for j in 0..8 {
            let pos = bit + i * 8 + j;
            value = (value << 1) | ((bytes[pos / 8] >> (7 - pos % 8)) & 1);
        }
        *out = value;
    }
    Some(f64::from_le_bytes(raw))
}

fn plausible_path_coord(value: f64) -> bool {
    value.is_finite() && value.abs() > PATH_MIN_COORDINATE && value.abs() < PATH_MAX_COORDINATE
}

/// Decode the longest bounded raw `(Y, X)` point run used by ACadSharp `TchPath`.
/// The result is an open polyline path; it does not infer a closed outline.
pub fn decode_tch_path(payload: &[u8]) -> Option<TarchPath> {
    let boundary = find_string_stream(payload)
        .map(|(start, _)| start)
        .unwrap_or(payload.len().checked_mul(8)?);
    let mut best = Vec::new();
    for offset in 0..boundary.saturating_sub(128) {
        let mut run = Vec::new();
        let mut cursor = offset;
        while cursor.checked_add(128)? <= boundary {
            let y = path_raw_f64_at(payload, cursor)?;
            let x = path_raw_f64_at(payload, cursor + 64)?;
            if !plausible_path_coord(x) || !plausible_path_coord(y) { break; }
            run.push([x, y]);
            cursor += 128;
        }
        if run.len() > best.len() { best = run; }
    }
    (best.len() >= 2).then_some(TarchPath {
        points: best,
        provenance: "ACadSharp TchPath/TchGeometry raw Y,X point run; bounded fixture verified",
    })
}

#[cfg(test)]
mod tests {
    use super::{decode_tch_dimension2, decode_tch_path};

    fn decode_b64(input: &[u8]) -> Vec<u8> {
        let mut out = Vec::new(); let mut acc = 0u32; let mut bits = 0;
        for c in input.iter().copied().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
            let v = match c { b'A'..=b'Z'=>c-b'A', b'a'..=b'z'=>c-b'a'+26, b'0'..=b'9'=>c-b'0'+52, b'+'=>62, b'/'=>63, _=>panic!("bad base64") } as u32;
            acc=(acc<<6)|v; bits+=6; if bits>=8 { bits-=8; out.push((acc>>bits) as u8); acc &= (1<<bits)-1; }
        } out
    }
    fn close_exact(a: f64, b: f64) { assert!((a-b).abs() < 1e-9, "{a} != {b}"); }
    fn close_path(a: f64, b: f64) { assert!((a-b).abs() < 1e-3, "{a} != {b}"); }

    #[test]
    fn decodes_index_pointer_path_fixture() {
        let bytes = decode_b64(include_bytes!("tarch_fixtures/IndexPointerFixture.b64"));
        let path = decode_tch_path(&bytes).expect("IndexPointerFixture should decode");
        assert_eq!(path.points.len(), 2);
        close_path(path.points[0][0], 45665.2489);
        close_path(path.points[0][1], 29070.1762);
        close_path(path.points[1][0], 46469.9009);
        close_path(path.points[1][1], 26579.0959);
        assert!(path.provenance.contains("ACadSharp TchPath"));
    }
    #[test]
    fn decodes_dimension_fixture_field_order_and_run() {
        let bytes = decode_b64(include_bytes!("tarch_fixtures/DimensionFixture.b64"));
        let d = decode_tch_dimension2(&bytes).expect("DimensionFixture should decode");
        close_exact(d.anchor[0], 38843.062490254);
        close_exact(d.anchor[1], 28951.984611632433);
        close_exact(d.anchor[2], 0.0);
        close_exact(d.direction, 2.0 * std::f64::consts::PI);
        close_exact(d.dimension_line_offset, -776.219286219748);
        assert_eq!(d.segments.len(), 5);
        for (got, want) in d.segments.iter().zip([1163.251707138319, 1200.0, 3136.2563740445767, 816.114746074898, 3666.2592433611135]) { close_exact(*got, want); }
        assert!(!d.is_angular);
        assert_eq!(d.dimension_arc_radius, None);
        assert!(d.provenance.contains("ACadSharp TchDimension2"));
    }

    #[test]
    fn rejects_truncated_or_unsupported_payloads() {
        assert!(decode_tch_dimension2(&[0; 64]).is_none());
        let bytes = decode_b64(include_bytes!("tarch_fixtures/DimensionFixture.b64"));
        assert!(decode_tch_dimension2(&bytes[..bytes.len()-8]).is_none());
    }

    #[test]
    fn decodes_angular_dimension_fixture() {
        let bytes = decode_b64(include_bytes!("tarch_fixtures/AngularDimensionFixture.b64"));
        let d = decode_tch_dimension2(&bytes).expect("AngularDimensionFixture should decode");
        // The stored anchor is the arc start point; the reference converter derives
        // the vertex from it, the direction and the radius.
        close_exact(d.anchor[0], 61381.15788181292);
        close_exact(d.anchor[1], 19960.02581766088);
        close_exact(d.direction, 1.5707963267948966);
        close_exact(d.dimension_line_offset, 200.0);
        assert!(d.is_angular);
        close_exact(d.segments[0], 0.7665192189529377);
        close_exact(d.dimension_arc_radius.expect("angular radius"), 2095.6620514568349);
    }
}
