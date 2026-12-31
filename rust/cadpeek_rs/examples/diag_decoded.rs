use _rust_core::domains::tarch::decode_binary_tarch_entity_scaled;
use acadrust::{DwgReader, EntityType};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let mut reader = DwgReader::from_file(path).expect("open dwg");
    let doc = reader.read().expect("read dwg");
    for e in doc.entities() {
        let EntityType::Unknown(u) = e else { continue };
        let cls = u.dxf_name.to_ascii_uppercase();
        if !matches!(
            cls.as_str(),
            "TCH_COORD" | "TCH_COMPOSING" | "TCH_RUPTURE" | "TCH_MULTILEADER" | "TCH_PATH_ARRAY" | "TCH_DIMENSION2"
        ) {
            continue;
        }
        let h = format!("{:X}", e.common().handle.value());
        let Some(d) = decode_binary_tarch_entity_scaled(e, 1.0) else {
            println!("{}|{}|DECODE_FAILED", h, cls);
            continue;
        };
        if d.label.is_none() && d.points.is_empty() && d.start.is_none()
            && d.dimension_run_unavailable_reason.is_none()
        {
            continue;
        }
        println!(
            "{}|{}|label={:?}|start={:?}|end={:?}|center={:?}|pts={}|texts={:?}|dim_reason={:?}|src={}",
            h, cls, d.label, d.start, d.end, d.center, d.points.len(), d.text_items,
            d.dimension_run_unavailable_reason, d.decoded_from
        );
    }
}
