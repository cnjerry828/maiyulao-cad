#![cfg(feature = "cli")]
//! Exercise the public inspection pipeline with independently constructed entities.
use _rust_core::fidelity_ext::{valid_custom_stroke, valid_custom_text};
use _rust_core::protocol::{CustomStroke, CustomTextSpan};
use _rust_core::{inspect_doc_rs, InspectOutput, ProbeInfo};
use acadrust::{entities::UnknownEntity, CadDocument, EntityType};

fn inspect(objects: &[(&str, &[(i32, &str)])]) -> InspectOutput {
    let mut doc = CadDocument::new();
    let mut probe = ProbeInfo::default();
    for &(class, groups) in objects {
        let mut obj = UnknownEntity::new(class);
        obj.raw_dxf_codes = Some(groups.iter().map(|&(k, v)| (k, v.to_owned())).collect());
        doc.add_entity(EntityType::Unknown(obj)).expect("add test object");
        if class.starts_with("TCH_") {
            probe.tianzheng_suspected = true;
            probe.tianzheng_custom_entities += 1;
        } else {
            probe.unknown_entities += 1;
        }
    }
    inspect_doc_rs("synthetic.dxf", &doc, probe, "Model", false).expect("inspect")
}

#[test]
fn native_stroke_without_proxy_is_not_missing() {
    let column = [(10, "50"), (20, "60"), (40, "10"), (41, "20")];
    let out = inspect(&[("TCH_COLUMN", &column)]);
    let c = out.proxy_coverage;
    assert_eq!((c.total, c.embedded, c.native_without_embedded, c.unresolved), (1, 0, 1, 0));
    assert!(!out.needs_oda_fallback);
    assert!(out.probe.tianzheng_suspected);

    // A successfully decoded column cannot cancel an unrelated unknown object.
    let mixed = inspect(&[("TCH_COLUMN", &column), ("UNSUPPORTED_OBJECT", &[])]);
    assert_eq!(mixed.proxy_coverage.unresolved, 1);
    assert_eq!(mixed.warning_counts["ACAD_PROXY_UNEXTRACTED"], 1);
    assert!(mixed.needs_oda_fallback);
    assert_eq!(mixed.oda_fallback_reason.as_deref(), Some("unknown_entities(1)"));
}

#[test]
fn unpositioned_label_and_collapsed_path_stay_unresolved() {
    let out = inspect(&[("TCH_TEXT", &[(1, "metadata only")])]);
    assert_eq!(out.proxy_coverage.unresolved, 1);
    assert!(out.needs_oda_fallback);
    assert_eq!(out.oda_fallback_reason.as_deref(), Some("unextracted_proxy_entities(1)"));
    let line = [(10, "1"), (20, "2"), (11, "1"), (21, "2")];
    assert_eq!(inspect(&[("VENDOR_LINE", &line)]).proxy_coverage.unresolved, 1);
}

#[test]
fn dxf_reconstruction_does_not_claim_embedded_graphics() {
    let line = [(10, "1"), (20, "2"), (11, "4"), (21, "5")];
    let out = inspect(&[("VENDOR_LINE", &line)]);
    assert_eq!(out.proxy_coverage.dxf_without_embedded, 1);
    assert_eq!(out.proxy_coverage.embedded, 0);
    assert!(!out.needs_oda_fallback);
}

#[test]
fn invalid_and_placeholder_primitives_do_not_count() {
    let mut stroke = CustomStroke {
        points: vec![[1.0, 1.0]; 2],
        closed: false,
        width_mul: 1.0,
        constant_width_world: 0.0,
        force_solid: false,
    };
    assert!(!valid_custom_stroke(&stroke));
    stroke.points[1][0] = f64::NAN;
    assert!(!valid_custom_stroke(&stroke));
    stroke.points[1][0] = 2.0;
    assert!(valid_custom_stroke(&stroke));
    let mut span = CustomTextSpan {
        text: "[PROXY: VENDOR]".into(),
        height: 1.0,
        ..Default::default()
    };
    assert!(!valid_custom_text(&span));
    span.text = "A".into();
    assert!(valid_custom_text(&span));
    span.height = 0.0;
    assert!(!valid_custom_text(&span));
}
