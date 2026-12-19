use maiyulao_cad::{domains::tarch::decode_tarch_entities, load_cad_doc};
use std::{collections::BTreeMap, path::Path};

#[test]
fn report_target_dwg_tarch_coverage() {
    let path = Path::new("/workspace/target.dwg");
    let (doc, probe) = load_cad_doc(path).expect("load target DWG");
    let report = decode_tarch_entities(&doc);
    let mut classes = BTreeMap::<String, usize>::new();
    let mut sources = BTreeMap::<String, usize>::new();
    let mut geometries = 0usize;
    let mut texts = 0usize;
    let mut samples = Vec::new();
    for entity in &report.entities {
        *classes.entry(entity.dxf_class.clone()).or_default() += 1;
        *sources.entry(entity.decoded_from.to_string()).or_default() += 1;
        if entity.start.is_some() && entity.end.is_some() { geometries += 1; }
        if entity.text.is_some() || entity.label.is_some() { texts += 1; }
        if samples.len() < 12 { samples.push((entity.handle.clone(), entity.dxf_class.clone(), entity.decoded_from, entity.start, entity.end, entity.text.clone().or_else(|| entity.label.clone()))); }
    }
    println!("TARGET_TARCH_REPORT={}", serde_json::json!({
        "version": probe.version_code,
        "probe_unknown_entities": probe.unknown_entities,
        "probe_extended_entities": probe.extended_entities,
        "total_tarch_entities": report.total_tarch_entities,
        "proxy_graphics_missing": report.proxy_graphics_missing,
        "decoded_count": report.decoded_count,
        "class_counts": classes,
        "source_counts": sources,
        "geometric_records_with_start_end": geometries,
        "semantic_text_or_label_records": texts,
        "samples": samples,
    }));
}
