//! Adobe big-table decoding and DCP table evaluation.
//!
//! The synthetic cases build their payloads with the DNG SDK's own encoder rules, so the decoder
//! is checked against the format rather than against a recorded blob. The real-file case runs
//! only where a Camera Raw install exists and then reads it, never writes to it.

use lx_profiles::{
    BigTable, BigTableError, CameraProfile, ENCODING_LINEAR, ENCODING_SRGB, HueSatMap, LookTable,
    decode_big_table, identity_matrix, parse_dcp, parse_look, table_fingerprint, write_synthetic_dcp,
};

/// The DNG SDK's base-85 alphabet, digit 0..=84.
const ALPHABET: &[u8; 85] =
    b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ.-:+=^!/*?`'|()[]{}@%$#";

/// `dng_big_table::BinaryToASCII`, the inverse of the decoder's `ASCIItoBinary`.
///
/// The SDK's decoder takes the first character of a group as the least-significant digit, so the
/// encoder writes digits least-significant first. A trailing group of `n` bytes carries `n + 1`
/// characters.
fn encode_base85(data: &[u8]) -> String {
    let mut out = String::new();
    let mut chunks = data.chunks_exact(4);
    for chunk in &mut chunks {
        let value = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let mut remaining = value;
        for _ in 0..5 {
            out.push(ALPHABET[(remaining % 85) as usize] as char);
            remaining /= 85;
        }
    }
    let rest = chunks.remainder();
    if !rest.is_empty() {
        let mut value = 0u32;
        for (i, byte) in rest.iter().enumerate() {
            value |= u32::from(*byte) << (8 * i);
        }
        for _ in 0..=rest.len() {
            out.push(ALPHABET[(value % 85) as usize] as char);
            value /= 85;
        }
    }
    out
}

/// Wrap a table body the way `EncodeAsBinary` does: uncompressed size, then a deflate stream.
fn encode_payload(body: &[u8]) -> String {
    let mut framed = Vec::new();
    framed.extend_from_slice(&(body.len() as u32).to_le_bytes());
    let mut zlib = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    std::io::Write::write_all(&mut zlib, body).expect("compress");
    framed.extend_from_slice(&zlib.finish().expect("finish"));
    encode_base85(&framed)
}

fn look_body(hue: u32, sat: u32, val: u32, encoding: u32, deltas: &[[f32; 3]]) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&0u32.to_le_bytes()); // btt_LookTable
    body.extend_from_slice(&1u32.to_le_bytes()); // version 1
    for value in [hue, sat, val] {
        body.extend_from_slice(&value.to_le_bytes());
    }
    for triple in deltas {
        for value in triple {
            body.extend_from_slice(&value.to_le_bytes());
        }
    }
    body.extend_from_slice(&encoding.to_le_bytes());
    body
}

fn rgb_body(divisions: u32, samples: &[[u16; 3]], primaries: u32, gamma: u32) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(&1u32.to_le_bytes()); // btt_RGBTable
    body.extend_from_slice(&1u32.to_le_bytes()); // version 1
    body.extend_from_slice(&3u32.to_le_bytes()); // dimensions
    body.extend_from_slice(&divisions.to_le_bytes());
    for triple in samples {
        for value in triple {
            body.extend_from_slice(&value.to_le_bytes());
        }
    }
    body.extend_from_slice(&primaries.to_le_bytes());
    body.extend_from_slice(&gamma.to_le_bytes());
    body.extend_from_slice(&0u32.to_le_bytes()); // gamut clip
    body.extend_from_slice(&1.0f64.to_le_bytes());
    body.extend_from_slice(&1.0f64.to_le_bytes());
    body
}

#[test]
fn identity_look_table_round_trips_through_the_adobe_encoding() {
    // A 6x2x1 table whose deltas are all zero leaves every pixel where it was.
    let deltas = vec![[0.0f32, 1.0, 1.0]; 6 * 2];
    let payload = encode_payload(&look_body(6, 2, 1, ENCODING_LINEAR, &deltas));
    let table = match decode_big_table(&payload).expect("decode") {
        BigTable::Look(table) => table,
        other => panic!("expected a look table, got {other:?}"),
    };
    assert_eq!((table.hue_divs, table.sat_divs, table.val_divs), (6, 2, 1));
    assert_eq!(table.encoding, ENCODING_LINEAR);
    assert_eq!(table.deltas.len(), 12);
    assert!(table.deltas.iter().all(|d| d == &[0.0, 1.0, 1.0]));
    // Every channel reads back unchanged, which is what an identity look must do.
    for rgb in [[0.2f32, 0.4, 0.6], [0.9, 0.1, 0.0], [0.5, 0.5, 0.5]] {
        let out = lx_profiles::apply_look_table(
            &LookTable {
                hue_divs: 6,
                sat_divs: 2,
                val_divs: 1,
                encoding: ENCODING_LINEAR,
                data: deltas.iter().flatten().copied().collect(),
            },
            rgb,
        );
        for channel in 0..3 {
            assert!(
                (out[channel] - rgb[channel]).abs() < 1e-5,
                "identity look moved {rgb:?} to {out:?}"
            );
        }
    }
}

#[test]
fn hue_shift_uses_the_dng_degree_scale() {
    // A single-cell table that shifts every hue by 60 degrees turns red into yellow.
    let deltas = vec![[60.0f32, 1.0, 1.0]; 6 * 2];
    let table = LookTable {
        hue_divs: 6,
        sat_divs: 2,
        val_divs: 1,
        encoding: ENCODING_LINEAR,
        data: deltas.iter().flatten().copied().collect(),
    };
    let out = lx_profiles::apply_look_table(&table, [1.0, 0.0, 0.0]);
    assert!(out[0] > 0.9 && out[1] > 0.9 && out[2] < 0.1, "red +60 deg = {out:?}");
}

#[test]
fn saturation_scale_and_monochrome_flag_follow_the_table() {
    // A table with zero saturation scale removes all colour, which the SDK flags as monochrome.
    let deltas = vec![[0.0f32, 0.0, 1.0]; 6 * 2];
    let payload = encode_payload(&look_body(6, 2, 1, ENCODING_LINEAR, &deltas));
    let table = match decode_big_table(&payload).expect("decode") {
        BigTable::Look(table) => table,
        other => panic!("expected a look table, got {other:?}"),
    };
    assert!(table.monochrome, "a zero saturation scale is a monochrome table");
    let out = lx_profiles::apply_look_table(
        &LookTable {
            hue_divs: 6,
            sat_divs: 2,
            val_divs: 1,
            encoding: ENCODING_LINEAR,
            data: deltas.iter().flatten().copied().collect(),
        },
        [0.8, 0.2, 0.4],
    );
    assert!((out[0] - out[1]).abs() < 1e-6 && (out[1] - out[2]).abs() < 1e-6, "grey {out:?}");
    assert!((out[0] - 0.8).abs() < 1e-6, "value is kept, {out:?}");
}

#[test]
fn rgb_table_samples_are_deltas_from_the_identity_ramp() {
    // All-zero deltas reproduce the identity ramp exactly, which is the encoder's contract.
    let edge = 4u32;
    let samples = vec![[0u16; 3]; (edge * edge * edge) as usize];
    let payload = encode_payload(&rgb_body(edge, &samples, 2, 2));
    let table = match decode_big_table(&payload).expect("decode") {
        BigTable::Rgb(table) => table,
        other => panic!("expected an RGB table, got {other:?}"),
    };
    assert_eq!(table.dimensions, 3);
    assert_eq!(table.divisions, edge);
    assert_eq!(table.primaries, 2);
    assert_eq!(table.gamma, 2);
    assert_eq!(table.samples.len(), (edge * edge * edge) as usize);
    let ramp = |index: u32| (index * 0xFFFF + (edge >> 1)) / (edge - 1);
    // R is slowest, then G, then B, so the last node is the white corner.
    let last = table.samples[table.samples.len() - 1];
    let expected = ramp(edge - 1) as f32 / 65535.0;
    for channel in last {
        assert!((channel - expected).abs() < 1e-6, "white corner {last:?}");
    }
    let first = table.samples[0];
    assert!(first.iter().all(|c| *c == 0.0), "black corner {first:?}");
}

#[test]
fn malformed_payloads_are_rejected_without_panicking() {
    // Empty text cannot carry a table.
    assert_eq!(decode_big_table(""), Err(BigTableError::BadEncoding));
    // A declared size beyond any legal lattice is refused before inflating. Four bytes only
    // produce one character plus a five-character group, so the declared word must still read
    // back exactly.
    let mut framed = Vec::new();
    framed.extend_from_slice(&u32::MAX.to_le_bytes());
    framed.extend_from_slice(&[0; 8]);
    let payload = encode_base85(&framed);
    assert!(
        matches!(decode_big_table(&payload), Err(BigTableError::BadSize(_))),
        "an oversized declaration must be refused, got {:?}",
        decode_big_table(&payload)
    );
    // A damaged deflate stream is reported, not trusted.
    let mut framed = Vec::new();
    framed.extend_from_slice(&64u32.to_le_bytes());
    framed.extend_from_slice(&[0xFF; 32]);
    let payload = encode_base85(&framed);
    assert_eq!(decode_big_table(&payload), Err(BigTableError::BadStream));
    // A look table with an illegal division count is refused.
    let body = look_body(0, 2, 1, ENCODING_LINEAR, &[]);
    let payload = encode_payload(&body);
    assert!(matches!(decode_big_table(&payload), Err(BigTableError::BadFormat(_))));
    // An unknown table type is unsupported rather than guessed at.
    let mut body = Vec::new();
    body.extend_from_slice(&99u32.to_le_bytes());
    body.extend_from_slice(&[0; 32]);
    let payload = encode_payload(&body);
    assert_eq!(decode_big_table(&payload), Err(BigTableError::Unsupported(99)));
}

#[test]
fn fingerprint_is_the_md5_of_the_uncompressed_table() {
    let deltas = vec![[0.0f32, 1.0, 1.0]; 6 * 2];
    let body = look_body(6, 2, 1, ENCODING_LINEAR, &deltas);
    let payload = encode_payload(&body);
    // The DNG SDK names a table by the MD5 of the inflated bytes.
    let expected = format!("{:032X}", u128::from_be_bytes(md5_hex(&body)));
    assert_eq!(table_fingerprint(&payload).unwrap(), expected);
}

fn md5_hex(data: &[u8]) -> [u8; 16] {
    lx_profiles::md5_for_tests(data)
}

#[test]
fn xmp_look_resolves_its_named_table() {
    let deltas = vec![[0.0f32, 1.0, 1.0]; 6 * 2];
    let body = look_body(6, 2, 1, ENCODING_LINEAR, &deltas);
    let payload = encode_payload(&body);
    let fingerprint = table_fingerprint(&payload).unwrap();
    let xml = format!(
        r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Look" crs:Name="Synthetic Look" crs:Group="Tests" crs:LookTable="{fingerprint}" crs:Table_{fingerprint}="{payload}"/></rdf:RDF></x:xmpmeta>"#
    );
    let look = parse_look(xml.as_bytes()).expect("parse");
    assert_eq!(look.name, "Synthetic Look");
    assert!(look.look_table.is_some(), "the named table must resolve");
    assert!(look.unresolved_tables.is_empty());
}

#[test]
fn xmp_look_that_names_a_table_it_does_not_carry_is_reported() {
    let xml = br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Look" crs:Name="Orphan" crs:RGBTable="0123456789ABCDEF0123456789ABCDEF"/></rdf:RDF></x:xmpmeta>"#;
    let look = parse_look(xml).expect("parse");
    assert!(look.rgb_table.is_none());
    assert_eq!(look.unresolved_tables, vec!["0123456789ABCDEF0123456789ABCDEF"]);
}

#[test]
fn dcp_huesat_map_is_applied_in_table_order() {
    // A 2.5D table (val_divs = 1) with a constant +60 degree shift at every hue cell.
    let hue = 6u32;
    let sat = 2u32;
    let data: Vec<f32> = (0..(hue * sat) as usize)
        .flat_map(|_| [60.0f32, 1.0, 1.0])
        .collect();
    let map = HueSatMap {
        hue_divs: hue,
        sat_divs: sat,
        val_divs: 1,
        encoding: ENCODING_LINEAR,
        data1: data,
        data2: None,
    };
    let out = lx_profiles::apply_huesat(&map, &map.data1, [1.0, 0.0, 0.0]);
    assert!(out[0] > 0.9 && out[1] > 0.9 && out[2] < 0.1, "red +60 deg = {out:?}");
}

#[test]
fn dcp_srgb_encoded_table_round_trips_through_srgb() {
    // The sRGB encoding wraps the table, so a neutral pixel must still come back neutral.
    let hue = 6u32;
    let sat = 2u32;
    let data: Vec<f32> = (0..(hue * sat) as usize)
        .flat_map(|_| [0.0f32, 1.0, 1.0])
        .collect();
    let map = HueSatMap {
        hue_divs: hue,
        sat_divs: sat,
        val_divs: 1,
        encoding: ENCODING_SRGB,
        data1: data,
        data2: None,
    };
    let input = [0.18f32, 0.18, 0.18];
    let out = lx_profiles::apply_huesat(&map, &map.data1, input);
    for channel in 0..3 {
        assert!(
            (out[channel] - input[channel]).abs() < 1e-4,
            "neutral {input:?} became {out:?}"
        );
    }
}

#[test]
fn synthetic_dcp_with_huesat_round_trips() {
    let mut profile = CameraProfile {
        unique_camera_model: "SyntheticCam".into(),
        name: "Synthetic With Table".into(),
        uuid: None,
        copyright: None,
        illuminant1: 21,
        illuminant2: None,
        color_matrix1: identity_matrix(),
        color_matrix2: None,
        calibration1: None,
        calibration2: None,
        forward_matrix1: None,
        forward_matrix2: None,
        huesat: Some(HueSatMap {
            hue_divs: 6,
            sat_divs: 2,
            val_divs: 1,
            encoding: ENCODING_LINEAR,
            data1: vec![0.0; 6 * 2 * 3],
            data2: None,
        }),
        look: None,
        tone_curve: None,
        baseline_exposure_offset: 0.25,
    };
    let bytes = write_synthetic_dcp(&profile);
    let parsed = parse_dcp(&bytes).expect("parse");
    assert!(parsed.huesat.is_some());
    assert!((parsed.baseline_exposure_offset - 0.25).abs() < 1e-3);
    profile.huesat = None;
    let bytes = write_synthetic_dcp(&profile);
    assert!(parse_dcp(&bytes).unwrap().huesat.is_none());
}

/// The installed Camera Raw roots, when this machine has them. Reads only.
#[test]
fn installed_camera_raw_tables_all_decode() {
    let roots = lx_profiles::installed_roots();
    if !roots.iter().any(|root| root.is_dir()) {
        eprintln!("no Camera Raw install on this machine; skipping");
        return;
    }
    let report = lx_profiles::scan_roots(&roots);
    let mut tables = 0usize;
    let mut failures = Vec::new();
    for entry in &report.entries {
        if entry.kind != Some(lx_profiles::ProfileKind::LookXmp) {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&entry.bytes) else {
            continue;
        };
        for (fingerprint, payload) in lx_profiles::bigtable_payloads(text) {
            tables += 1;
            if let Err(error) = decode_big_table(&payload) {
                failures.push(format!("{} {fingerprint}: {error}", entry.display_name));
            }
        }
    }
    eprintln!("decoded {tables} installed tables, {} failures", failures.len());
    assert!(tables > 0, "an install should carry at least one look table");
    assert!(failures.is_empty(), "undecoded tables: {failures:?}");
}

#[test]
fn xmp_identity_rgb_preserves_channel_order(){
    let payload=encode_payload(&rgb_body(2,&[[0;3];8],4,0));
    let fp=table_fingerprint(&payload).unwrap();
    let xml=format!(r#"<x xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Look" crs:RGBTable="{fp}" crs:Table_{fp}="{payload}"/>"#);
    let look=lx_profiles::PreparedLook::parse(xml.as_bytes(),false).unwrap();
    let input=[0.8,0.3,0.2];
    for (x,y) in input.into_iter().zip(look.pixel(input,1., true)){assert!((x-y).abs()<1e-5);}
}

#[test]
fn xmp_hsv_gray_lanes(){
    let deltas: Vec<_>=(0..36).map(|i|[(i as f32-18.)*0.1,0.9,0.95]).collect();
    let payload=encode_payload(&look_body(6,3,2,ENCODING_SRGB,&deltas));
    let fp=table_fingerprint(&payload).unwrap();
    let xml=format!(r#"<x xmlns:crs="http://ns.adobe.com/camera-raw-settings/1.0/" crs:PresetType="Look" crs:LookTable="{fp}" crs:Table_{fp}="{payload}" crs:ConvertToGrayscale="True" crs:GrayMixerRed="20" crs:GrayMixerPurple="-30"/>"#);
    let look=lx_profiles::PreparedLook::parse(xml.as_bytes(),false).unwrap();
    let mut input:Vec<_>=(0..4004).map(|i|((i*117)%701) as f32/701.).collect();
    input[0]=f32::NAN;
    input[1]=-0.;
    let mut reference=input.clone();
    for px in reference.chunks_exact_mut(4){look.strip(px,1.3, true);}
    look.strip(&mut input,1.3, true);
    assert!(input.iter().zip(reference).all(|(a,b)|(a-b).abs()<1e-5));
}
