use _rust_core::domains::tarch_binary::{
    extract_dimension2_run_stream, extract_dimension2_run_t7, find_string_stream, TchBitReader,
};
use acadrust::{DwgReader, EntityType};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut reader = DwgReader::from_file(&args[1]).expect("open");
    let doc = reader.read().expect("read");
    for e in doc.entities() {
        let EntityType::Unknown(u) = e else { continue };
        let h = format!("{:X}", e.common().handle.value());
        if !["A7AB", "5BB58", "5BB59"].contains(&h.as_str()) {
            continue;
        }
        let raw = u.raw_dwg_data.as_deref().unwrap();
        let end = (raw.len() as i64 * 8 - u.dwg_handle_bits.max(0)).max(0);
        let stream = find_string_stream(raw, end);
        let ss = stream.map(|s| s.0).unwrap();
        println!("{} hbits={} end={} stream={:?}", h, u.dwg_handle_bits, end, stream);
        println!(
            "  orig={:?}",
            extract_dimension2_run_stream(raw, ss).map(|r| (r.anchor_bit, r.end_bit, r.anchor, r.segments))
        );
        println!(
            "  t7  ={:?}",
            extract_dimension2_run_t7(raw, ss).map(|r| (
                r.anchor_bit,
                r.end_bit,
                r.anchor,
                r.direction,
                r.dimline_offset_paper,
                r.segments
            ))
        );
        // Dump detailed candidate windows in the plausible anchor interval.
        for anchor_bit in 200..ss.min(900) {
            let mut r = TchBitReader::new(raw, anchor_bit);
            let x = r.read_bit_double_strict();
            let y = r.read_bit_double_strict();
            let z = r.read_bit_double_strict();
            let (Some((xv, xs)), Some((yv, ys)), Some((_, zs))) = (x, y, z) else {
                continue;
            };
            let coord_ok = |(v, s): (f64, u8)| -> bool {
                (s == 0 && v.is_finite() && v.abs() >= 1e-6 && v.abs() < 1e8) || s == 2
            };
            if !coord_ok((xv, xs)) || !coord_ok((yv, ys)) || zs != 2 {
                continue;
            }
            let dir = r.read_bit_double_strict();
            let off = r.read_bit_double_strict();
            let sel = TchBitReader::new(raw, r.position).read_bits(2);
            let cnt = TchBitReader::new(raw, r.position + 2).read_bits(8).unwrap_or(0) as usize;
            println!(
                "  CAND anchor={} x=({},{}) y=({},{}) zsel={} pos_after_z={} dir={:?} off={:?} count_sel={:?} count={} count_pos={}",
                anchor_bit, xv, xs, yv, ys, zs, r.position - 66, dir, off, sel, cnt, r.position
            );
            if sel == Some(1) && (1..=64).contains(&cnt) {
                r.position += 10;
                let mut segs = Vec::new();
                for _ in 0..cnt {
                    match r.read_bit_double_strict() {
                        Some((v, s)) => segs.push((v, s)),
                        None => {
                            segs.push((f64::NAN, 255));
                            break;
                        }
                    }
                }
                println!("    segs={:?} end={}", segs, r.position);
            }
        }
    }
}
