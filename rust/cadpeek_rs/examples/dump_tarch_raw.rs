use acadrust::{DwgReader, EntityType};
use std::fs;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let out = &args[2];
    let mut reader = DwgReader::from_file(path).expect("open dwg");
    let doc = reader.read().expect("read dwg");
    let mut lines = Vec::new();
    for e in doc.entities() {
        if let EntityType::Unknown(u) = e {
            let cls = u.dxf_name.to_ascii_uppercase();
            if matches!(
                cls.as_str(),
                "TCH_COORD"
                    | "TCH_COMPOSING"
                    | "TCH_RUPTURE"
                    | "TCH_MULTILEADER"
                    | "TCH_PATH_ARRAY"
                    | "TCH_DIMENSION2"
            ) {
                let raw = u.raw_dwg_data.as_deref().unwrap_or(&[]);
                let hex: String = raw.iter().map(|b| format!("{:02X}", b)).collect();
                lines.push(format!(
                    "{}|{}|{}|ver={:?}|mode={:?}|hbits={:?}|len={}|hex={}",
                    format!("{:X}", e.common().handle.value()),
                    cls,
                    e.common().layer,
                    u.dwg_source_version,
                    u.common.entity_mode,
                    u.dwg_handle_bits,
                    raw.len(),
                    hex
                ));
            }
        }
    }
    fs::write(out, lines.join("\n") + "\n").expect("write");
    println!("wrote {} lines to {}", lines.len(), out);
}
