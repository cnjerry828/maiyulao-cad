use _rust_core::domains::tarch_binary::{find_string_stream, TchBitReader};
use _rust_core::domains::tarch_tch::{common_payload_start, is_t20_0c13_header};
use acadrust::{DwgReader, EntityType};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let mut reader = DwgReader::from_file(path).expect("open dwg");
    let doc = reader.read().expect("read dwg");
    let targets = ["A7AB", "5BB58", "5BB59", "100056", "17BE"];
    for e in doc.entities() {
        let EntityType::Unknown(u) = e else { continue };
        let h = format!("{:X}", e.common().handle.value());
        if !targets.contains(&h.as_str()) {
            continue;
        }
        let raw = u.raw_dwg_data.as_deref().unwrap_or(&[]);
        let ver = u.dwg_source_version.unwrap();
        let ps = common_payload_start(raw, u.dwg_handle_bits, ver);
        let stream_end = (raw.len() as i64 * 8 - u.dwg_handle_bits.max(0)).max(0);
        let stream = find_string_stream(raw, stream_end);
        let hdr = ps.is_some_and(|p| is_t20_0c13_header(raw, p));
        println!("=== {} {} len={} hbits={} ps={:?} hdr={} stream={:?}",
            h, u.dxf_name, raw.len(), u.dwg_handle_bits, ps, hdr, stream);
        if let (Some(p), Some((ss, _))) = (ps, stream) {
            println!("  payload hex (ps..ss): {}",
                raw[(p >> 3) as usize..((ss + 7) >> 3) as usize].iter()
                    .map(|b| format!("{:02X}", b)).collect::<String>());
            for marker in [0x0213u64, 0x0413, 0x0713, 0x0c13] {
                let hits: Vec<i64> = (p..ss.saturating_sub(16)).filter(|&pos| {
                    TchBitReader::new(raw, pos).read_bits(16) == Some(marker)
                }).collect();
                if !hits.is_empty() {
                    println!("  marker {:04X} at {:?}", marker, &hits[..hits.len().min(12)]);
                }
            }
        }
    }
}
