use _rust_core::domains::tarch::decode_binary_tarch_entity_scaled;
use _rust_core::domains::tarch_binary::{
    decode_binary_payload_with_stream, find_string_stream, read_string_stream_at,
};
use acadrust::{DwgReader, EntityType};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let mut reader = DwgReader::from_file(path).expect("open dwg");
    let doc = reader.read().expect("read dwg");
    let targets = ["17EB", "19F1", "5225", "66C9", "A7B3", "A3DCB", "A7B0", "4FD0"];
    for e in doc.entities() {
        let EntityType::Unknown(u) = e else { continue };
        let cls = u.dxf_name.to_ascii_uppercase();
        if !matches!(
            cls.as_str(),
            "TCH_COORD" | "TCH_COMPOSING" | "TCH_RUPTURE" | "TCH_MULTILEADER" | "TCH_PATH_ARRAY"
        ) {
            continue;
        }
        let Some(raw) = u.raw_dwg_data.as_deref() else { continue };
        let h = format!("{:X}", e.common().handle.value());
        if args.len() > 2 && !targets.contains(&h.as_str()) {
            continue;
        }
        let decoded = decode_binary_tarch_entity_scaled(e, 1.0);
        let stream_end_bit = (raw.len() as i64 * 8 - u.dwg_handle_bits.max(0)).max(0);
        let stream = find_string_stream(raw, stream_end_bit);
        let payload = decode_binary_payload_with_stream(raw, Some(stream));
        let entries = stream
            .and_then(|(s, t)| read_string_stream_at(raw, s, t))
            .map(|st| st.entries.iter().map(|e| e.text.clone()).collect::<Vec<_>>())
            .unwrap_or_default();
        if let Some(d) = &decoded {
            println!(
                "{}|{}|{}|label={:?}|start={:?}|end={:?}|center={:?}|pts={}|texts={:?}|props={:?}|height={:?}",
                h, cls, e.common().layer, d.label, d.start, d.end, d.center, d.points.len(),
                d.text_items, d.properties, d.height
            );
        } else {
            println!("{}|{}|{}|DECODE_FAILED", h, cls, e.common().layer);
        }
        if args.len() > 2 {
            println!("  entries={:?}", entries);
            println!("  payload.texts={:?} props={:?}", payload.text_items, payload.properties);
            println!("  triples={}", payload.point_triples.len());
        }
    }
}
