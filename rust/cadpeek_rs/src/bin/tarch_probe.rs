use _rust_core::{domains::tarch::{classify_tarch_class, debug_tarch_stream_strings, decode_tarch_entities}, load_cad_doc};
use acadrust::entities::ExtendedEntityData;
use acadrust::EntityType;
use std::{collections::BTreeMap, path::Path};

fn hex_edges(bytes: &[u8]) -> serde_json::Value {
    let edge = 96usize;
    let full_hex = if bytes.len() <= 400 {
        Some(bytes.iter().map(|b| format!("{b:02x}")).collect::<String>())
    } else {
        None
    };
    serde_json::json!({
        "len": bytes.len(),
        "full_hex": full_hex,
        "head_hex": bytes.iter().take(edge).map(|b| format!("{b:02x}")).collect::<String>(),
        "tail_hex": bytes.iter().rev().take(edge).collect::<Vec<_>>().into_iter().rev().map(|b| format!("{b:02x}")).collect::<String>(),
    })
}

fn main() {
    let path = std::env::args().nth(1).expect("usage: tarch_probe <drawing.dwg>");
    let (doc, probe) = load_cad_doc(Path::new(&path)).expect("load target DWG");
    let report = decode_tarch_entities(&doc);
    let mut classes = BTreeMap::<String, usize>::new();
    let mut class_payloads = BTreeMap::<String, usize>::new();
    let mut class_payload_bytes = BTreeMap::<String, usize>::new();
    let mut class_decoded_entities = BTreeMap::<String, usize>::new();
    let mut class_semantic_records = BTreeMap::<String, usize>::new();
    let mut class_geometric_records = BTreeMap::<String, usize>::new();
    let mut class_decoded_handles = BTreeMap::<String, std::collections::BTreeSet<String>>::new();
    let mut sources = BTreeMap::<String, usize>::new();
    let mut geometric_records = 0usize;
    let mut semantic_records = 0usize;
    let mut native_payload_entities = 0usize;
    let mut native_payload_bytes = 0usize;
    let mut extended_payload_entities = 0usize;
    let mut extended_payload_bytes = 0usize;
    let mut raw_samples = Vec::new();
    let mut raw_sample_counts = BTreeMap::<String, usize>::new();
    for ent in doc.entities() {
        let (class, payload_len) = match ent {
            EntityType::Unknown(u) => {
                let Some(_) = classify_tarch_class(&u.dxf_name) else { continue };
                if let Some(raw) = u.raw_dwg_data.as_ref() {
                    native_payload_entities += 1;
                    native_payload_bytes += raw.len();
                }
                (u.dxf_name.clone(), u.raw_dwg_data.as_ref().map_or(0, Vec::len))
            }
            EntityType::Extended(ext) => {
                let ExtendedEntityData::Proxy(p) = &ext.data else { continue };
                let Some(_) = classify_tarch_class(&p.dxf_subclass) else { continue };
                let payload = p.payload.data();
                if !payload.is_empty() {
                    extended_payload_entities += 1;
                    extended_payload_bytes += payload.len();
                }
                (p.dxf_subclass.clone(), payload.len())
            }
            _ => continue,
        };
        *classes.entry(class.clone()).or_default() += 1;
        let class_sample_count = raw_sample_counts.entry(class.clone()).or_default();
        if *class_sample_count < 2 {
            *class_sample_count += 1;
            let handle = match ent {
                EntityType::Unknown(u) => format!("{:X}", u.common.handle.value()),
                EntityType::Extended(ext) => format!("{:X}", ext.common.handle.value()),
                _ => String::new(),
            };
            let bytes = match ent {
                EntityType::Unknown(u) => u.raw_dwg_data.as_deref().unwrap_or(&[]).to_vec(),
                EntityType::Extended(ext) => match &ext.data {
                    ExtendedEntityData::Proxy(p) => p.payload.data(),
                    _ => Vec::new(),
                },
                _ => Vec::new(),
            };
            raw_samples.push(serde_json::json!({
                "handle": handle,
                "class": class,
                "strings": debug_tarch_stream_strings(&bytes),
                "payload": hex_edges(&bytes),
            }));
        }
        if payload_len > 0 {
            *class_payloads.entry(class.clone()).or_default() += 1;
            *class_payload_bytes.entry(class.clone()).or_default() += payload_len;
        }
    }
    let mut samples = Vec::new();
    for entity in &report.entities {
        *sources.entry(entity.decoded_from.to_string()).or_default() += 1;
        let class = entity.dxf_class.clone();
        *class_decoded_entities.entry(class.clone()).or_default() += 1;
        class_decoded_handles.entry(class.clone()).or_default().insert(entity.handle.clone());
        if entity.start.is_some() && entity.end.is_some() {
            geometric_records += 1;
            *class_geometric_records.entry(class.clone()).or_default() += 1;
        }
        if entity.text.is_some() || entity.label.is_some() {
            semantic_records += 1;
            *class_semantic_records.entry(class.clone()).or_default() += 1;
        }
        if samples.len() < 16 {
            samples.push(serde_json::json!({
                "handle": entity.handle,
                "class": entity.dxf_class,
                "source": entity.decoded_from,
                "start": entity.start,
                "end": entity.end,
                "text": entity.text.as_ref().or(entity.label.as_ref()),
                "experimental": entity.experimental_heuristic,
            }));
        }
    }
    println!("{}", serde_json::json!({
        "version": probe.version_code,
        "probe_unknown_entities": probe.unknown_entities,
        "probe_extended_entities": probe.extended_entities,
        "total_tarch_entities": report.total_tarch_entities,
        "proxy_graphics_missing": report.proxy_graphics_missing,
        "decoded_count": report.decoded_count,
        "class_counts": classes,
        "class_payload_entities": class_payloads,
        "class_payload_bytes": class_payload_bytes,
        "class_decoded_records": class_decoded_entities,
        "class_semantic_records": class_semantic_records,
        "class_geometric_records": class_geometric_records,
        "class_decoded_source_handles": class_decoded_handles.into_iter().map(|(class, handles)| (class, handles.into_iter().collect::<Vec<_>>())).collect::<BTreeMap<_, _>>(),
        "raw_payload_entities": {"unknown_native": native_payload_entities, "proxy_extended": extended_payload_entities},
        "raw_payload_bytes": {"unknown_native": native_payload_bytes, "proxy_extended": extended_payload_bytes},
        "source_counts": sources,
        "geometric_records_with_start_end": geometric_records,
        "semantic_text_or_label_records": semantic_records,
        "raw_samples": raw_samples,
        "samples": samples,
    }));
}
