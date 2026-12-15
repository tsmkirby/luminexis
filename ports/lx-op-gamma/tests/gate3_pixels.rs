//! Gate 3: pixels - bytes, in fact - bit for bit at tolerance 0.
//!
//! Every capture this gate reads is an `.out.bin` of raw BGR(A) bytes, so the comparison is on the byte
//! itself and there is no epsilon to spend. Three families:
//!
//! * `ordinary-byte-encode_*`: the normal conversion, its exact BGR order, the untouched byte 3, and the
//!   765-row half-step lattice that pins the inlined `roundf`;
//! * `overlay-transfer-and-mix` and `all-false-color-channels`: the three overlays, including the polar
//!   hue sweeps and every ordinal selector;
//! * `shape-history-and-no-gamma_*`: the format and shape guards.
//!
//! Byte 3 is a canary (`0xA5`) in every row, prefilled by the caller: the module never writes it, and
//! neither does the port.

mod common;

use common::{as_f32, ctx, f32s, fixtures, load, mask_mix};
use lx_op_gamma::{display, process, Branch, Roi};

/// Run one pixel list through `process` and return the bytes.
fn run(px: &[f32], flags: i32, pref: &str, mix: f32) -> (Vec<u8>, Branch) {
    let n = px.len() / 4;
    let mut out = vec![0xA5u8; n * 4];
    let c = ctx(flags, pref, mix);
    let o = process(px, &Roi::new(n as i32, 1), 4, &mut out, &Roi::new(n as i32, 1), &c).unwrap();
    (out, o.branch)
}

#[test]
fn the_ordinary_byte_encode_matches_every_captured_row() {
    let dir = fixtures();
    let v = load(&dir.join("ordinary-byte-encode_bytes.json"));
    let input = f32s(&dir.join("ordinary-byte-encode_bytes.in.f32"));
    let want = common::bytes(&dir.join("ordinary-byte-encode_bytes.out.bin"));
    assert_eq!(want.len(), input.len(), "one byte per lane");

    let (got, branch) = run(&input, 0, "monochrome", 0.3);
    assert_eq!(branch, Branch::Bytes);
    assert_eq!(got, want, "every byte, including the 0xA5 canary in lane 3");

    // The per-row table, so a future change names the row that moved.
    let mut rows = 0;
    for row in v["values"].as_array().unwrap() {
        let label = row["label"].as_str().unwrap();
        let px: Vec<f32> = row["in_rgba"].as_array().unwrap().iter().map(as_f32).collect();
        let expect: Vec<u8> = row["out_bytes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as u8)
            .collect();
        let (one, _) = run(&px, 0, "monochrome", 0.3);
        assert_eq!(one, expect, "{label}");
        assert_eq!(one[3], 0xA5, "{label}: byte 3 is the caller's");
        assert!(row["byte3_preserved"].as_bool().unwrap());
        rows += 1;
    }
    assert_eq!(rows, 19, "the plan's value rows");
    assert!(v["byte3_all_preserved"].as_bool().unwrap());
    assert_eq!(v["byte3_canary"].as_u64().unwrap(), 0xA5);
}

#[test]
fn the_half_step_lattice_pins_the_shipped_rounding() {
    let dir = fixtures();
    let v = load(&dir.join("ordinary-byte-encode_bytes.json"));
    let input = f32s(&dir.join("ordinary-byte-encode_halfstep.in.f32"));
    let want = common::bytes(&dir.join("ordinary-byte-encode_halfstep.out.bin"));
    let (got, branch) = run(&input, 0, "monochrome", 0.3);
    assert_eq!(branch, Branch::Bytes);
    assert_eq!(got, want, "all 765 lattice rows");

    // The table beside the buffers: each row's own byte and its scaled-product bits, so a divergence
    // can be attributed to the multiply or to the round.
    let rows = v["half_steps"].as_array().unwrap();
    assert_eq!(rows.len(), 765, "255 lattice points x 3 probes");
    let mut checked = 0;
    for (i, row) in rows.iter().enumerate() {
        let bits = u32::from_str_radix(row["in_bits"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap();
        let x = f32::from_bits(bits);
        let scaled = f32::from_bits(
            u32::from_str_radix(row["scaled_bits"].as_str().unwrap().trim_start_matches("0x"), 16).unwrap(),
        );
        assert_eq!(255.0 * x, scaled, "row {i}: the multiply is the recorded one");
        assert_eq!(got[i * 4 + 1], row["out_byte"].as_u64().unwrap() as u8, "row {i} byte");
        checked += 1;
    }
    assert_eq!(checked, 765);
    assert_eq!(v["half_step_rows"].as_u64().unwrap(), 765);
}

#[test]
fn the_overlay_modes_match_every_captured_row() {
    let dir = fixtures();
    let v = load(&dir.join("overlay-transfer-and-mix.json"));
    let mut rows = 0;
    let mut mask_rows = 0;
    let mut mono_rows = 0;
    let mut false_color_rows = 0;
    for p in v["probes"].as_array().unwrap() {
        let mode = p["mode"].as_str().unwrap();
        let mix = mask_mix(p["mix"].as_str().unwrap());
        let flags = p["flags"].as_i64().unwrap() as i32;

        let px_in = p["in_rgba"].as_array().unwrap();
        let out_expect = p["out_bytes"].as_array().unwrap();
        assert_eq!(px_in.len(), out_expect.len(), "one output row per input pixel");

        let mut px: Vec<f32> = Vec::with_capacity(px_in.len() * 4);
        let mut expect: Vec<u8> = Vec::with_capacity(out_expect.len() * 4);
        for lane in px_in {
            let q: Vec<f32> = lane.as_array().unwrap().iter().map(as_f32).collect();
            assert_eq!(q.len(), 4);
            px.extend_from_slice(&q);
        }
        for lane in out_expect {
            let q: Vec<u8> = lane.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect();
            assert_eq!(q.len(), 4);
            expect.extend_from_slice(&q);
        }
        let pref = if mode == "channel false-color" { "false color" } else { "monochrome" };
        let (got, branch) = run(&px, flags, pref, mix);
        assert_eq!(
            got, expect,
            "{mode} mix {} alpha {} value {}",
            p["mix"],
            as_f32(&p["alpha"]),
            p["value"]
        );
        match mode {
            "mask only" => {
                assert_eq!(branch, Branch::Mask);
                mask_rows += 1;
            }
            "channel monochrome" => {
                assert_eq!(branch, Branch::ChannelMonochrome);
                mono_rows += 1;
            }
            "channel false-color" => {
                assert_eq!(branch, Branch::ChannelFalseColor);
                false_color_rows += 1;
            }
            other => panic!("unknown mode {other}"),
        }
        assert!(p["byte3_preserved"].as_bool().unwrap());
        rows += 1;
    }
    assert_eq!(rows, 972, "three modes x six mixes x nine values x six alphas");
    assert_eq!(mask_rows, 324);
    assert_eq!(mono_rows, 324);
    assert_eq!(false_color_rows, 324);
}

#[test]
fn every_false_colour_channel_matches_its_captured_bytes() {
    let dir = fixtures();
    let v = load(&dir.join("all-false-color-channels.json"));
    let mut rows = 0;
    let mut sweeps = 0;
    for p in v["probes"].as_array().unwrap() {
        if p.get("sector_sweep").is_some() {
            // The hue sweeps carry their own per-step table.
            let channel = p["channel"].as_str().unwrap();
            let selector = selector_of(channel);
            let flags = display::CHANNEL | display::OUTPUT | selector;
            let mut steps = 0;
            for step in p["out_bytes"].as_array().unwrap() {
                let h = as_f32(&step["h"]);
                let px = [0.5f32, h, 0.5, 0.5];
                let expect: Vec<u8> = step["out"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|x| x.as_u64().unwrap() as u8)
                    .collect();
                let (got, branch) = run(&px, flags, "false color", 0.3);
                assert_eq!(branch, Branch::ChannelFalseColor);
                assert_eq!(got, expect, "{channel} h={h}");
                steps += 1;
            }
            assert_eq!(steps, 19, "{channel}: every twelfth of the hue circle plus the ends");
            sweeps += 1;
            continue;
        }
        let flags = p["flags"].as_i64().unwrap() as i32;
        let pref = p["pref"].as_str().unwrap();
        let px_in = p["in_rgba"].as_array().unwrap();
        let px: Vec<f32> = if px_in[0].is_array() {
            px_in[0].as_array().unwrap().iter().map(as_f32).collect()
        } else {
            px_in.iter().map(as_f32).collect()
        };
        let expect: Vec<u8> = p["out_bytes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|x| x.as_u64().unwrap() as u8)
            .collect();
        let (got, branch) = run(&px, flags, pref, 0.3);
        assert_eq!(
            got, expect,
            "{} {} {} flags {flags}",
            p["channel"], p["value"], pref
        );
        let channel_branch = flags & display::CHANNEL != 0 && flags & display::ANY != 0;
        if channel_branch && pref == "false color" {
            assert_eq!(branch, Branch::ChannelFalseColor);
        }
        rows += 1;
    }
    assert_eq!(rows, 288, "18 channels x 2 mask x 2 output x 2 preferences x 2 values");
    assert_eq!(sweeps, 3, "LCh h, HSL H and Jz hz");
}

#[test]
fn the_format_and_shape_guards_match_every_captured_row() {
    let dir = fixtures();
    let mut cases = 0;
    let mut byte_rows = 0;
    let mut guard = 0;
    let mut refused = 0;
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .filter(|n| {
            // The `_history` companion holds the row decisions, not a pixel case.
            n.starts_with("shape-history-and-no-gamma_") && n.ends_with(".json") && !n.contains("_history")
        })
        .collect();
    names.sort();
    for name in names {
        let stem = name.trim_end_matches(".json");
        let v = load(&dir.join(format!("{stem}.json")));
        let channels = v["in_channels"].as_u64().unwrap() as usize;
        // The 5-channel rows were refused before the module ran, so the capture's ROI is all zeros;
        // the intended extents are in the case name (`…_17x9_5ch_…`).
        let dims = stem
            .split('_')
            .find(|p| {
                let mut it = p.split('x');
                matches!(
                    (it.next().map(|a| a.parse::<i32>()), it.next().map(|b| b.parse::<i32>())),
                    (Some(Ok(_)), Some(Ok(_)))
                )
            })
            .unwrap_or_else(|| panic!("no dimensions in {stem}"));
        let (w, h) = {
            let mut it = dims.split('x');
            let a: i32 = it.next().unwrap().parse().unwrap();
            let b: i32 = it.next().unwrap().parse().unwrap();
            (a, b)
        };
        let input = f32s(&dir.join(format!("{stem}.in.f32")));
        let want = common::bytes(&dir.join(format!("{stem}.out.bin")));
        // The harness prefills a byte destination with the 0xA5 canary and a float scratch with zeros;
        // the module never writes byte 3, so the difference is visible in the capture.
        let fill = if v["write_ran"].as_bool().unwrap() { 0xA5u8 } else { 0u8 };
        let mut out = vec![fill; want.len()];
        let c = ctx(0, "monochrome", 0.3);
        let samples = (w * h) as usize;

        // The capture's `5ch` rows are the harness refusing the call when the input buffer is short of
        // `samples * channels` floats; the port refuses identically. Where the harness happened to
        // supply enough, the guard runs.
        let need = samples * channels;
        if input.len() < need {
            assert_eq!(
                process(&input, &Roi::new(w, h), channels, &mut out, &Roi::new(w, h), &c),
                Err(lx_op_gamma::Error::BufferTooSmall),
                "{stem}"
            );
            assert_eq!(v["rc"].as_i64().unwrap(), -1, "{stem}: the capture refused too");
            refused += 1;
            cases += 1;
            continue;
        }

        let o = process(&input, &Roi::new(w, h), channels, &mut out, &Roi::new(w, h), &c).unwrap();

        // The capture's own "shape" axis changes only the input *buffer's* extent, not the ROI pair:
        // the harness hands the module the same roi_in and roi_out either way, so a four-channel input
        // always reaches the byte conversion. What differs is which buffer it was given - a byte
        // destination, or a float scratch that is `samples*4` bytes of the same output followed by the
        // caller's zeros.
        assert_eq!(out, want, "{stem}");
        match o.branch {
            Branch::Bytes => {
                assert_eq!(channels, 4, "{stem}: only a four-channel input writes bytes");
                assert_eq!(out[..samples * 4], want[..samples * 4], "{stem} output");
                assert!(
                    want[samples * 4..].iter().all(|b| *b == 0),
                    "{stem}: the scratch beyond the output is the caller's zeros"
                );
                byte_rows += 1;
            }
            Branch::FormatGuard => {
                assert_ne!(channels, 4, "{stem}: the guard is for another channel count");
                assert!(o.trouble);
                assert_eq!(
                    out[..samples * channels.min(4) * 4],
                    want[..samples * channels.min(4) * 4],
                    "{stem}: the guard's float copy"
                );
                guard += 1;
            }
            other => panic!("{stem}: unexpected {other:?}"),
        }
        cases += 1;
    }
    assert_eq!(cases, 36, "3 captured dimensions x 4 channel counts x 3 shapes");
    // The four-channel rows always write; the 1- and 3-channel rows take the format guard; and the
    // 5-channel rows are refused wherever the harness's buffer was short of `samples * 5` floats - which
    // is the "same" shape at every dimension, plus the two 17x9 shapes whose buffers are smaller still.
    assert_eq!(byte_rows, 9, "3 dimensions x 3 shapes on the valid four-channel path");
    assert_eq!(guard, 22, "the 1- and 3-channel rows, plus the 5-channel rows with enough buffer");
    assert_eq!(refused, 5, "the 5-channel rows the harness could not supply");
}

#[test]
fn a_five_channel_buffer_is_refused_rather_than_read_past() {
    // The capture's `5ch` rows are the harness refusing the call (`input buffer too small`), because the
    // module would need `samples * 5` floats and the harness supplied `samples * 4`. The port refuses
    // the same way instead of reading past the buffer.
    let input = vec![0.5f32; 4];
    let mut out = vec![0u8; 16];
    let c = ctx(0, "monochrome", 0.3);
    assert_eq!(
        process(&input, &Roi::new(1, 1), 5, &mut out, &Roi::new(1, 1), &c),
        Err(lx_op_gamma::Error::BufferTooSmall)
    );
}

#[test]
fn the_shape_guard_leaves_a_valid_mismatched_output_untouched() {
    // A four-channel input whose ROI sizes differ writes nothing at all - the capture's
    // `4ch_different_width` and `4ch_different_height` rows hold the guard's float scratch instead of
    // bytes, and no row of them can be a byte write.
    let input = vec![0.5f32; 8];
    let mut out = vec![0xA5u8; 16];
    let c = ctx(0, "monochrome", 0.3);
    let o = process(&input, &Roi::new(1, 2), 4, &mut out, &Roi::new(2, 1), &c).unwrap();
    assert_eq!(o.branch, Branch::ShapeMismatch);
    assert_eq!(out, vec![0xA5u8; 16]);
    assert!(!o.trouble, "a valid format never sets the trouble message");
}

/// The ordinal selector a channel name maps to (`PIPE:74-92`).
fn selector_of(channel: &str) -> i32 {
    match channel {
        "Lab L" | "L" => display::channel::L,
        "Lab a" | "a" => display::channel::A,
        "Lab b" | "b" => display::channel::B,
        "R" => display::channel::R,
        "G" => display::channel::G,
        "B" => display::channel::B_CHANNEL,
        "gray" => display::channel::GRAY,
        "LCh C" => display::channel::LCH_C,
        "LCh h" => display::channel::LCH_H,
        "HSL H" => display::channel::HSL_H,
        "HSL S" => display::channel::HSL_S,
        "HSL l" => display::channel::HSL_L,
        "Jz Jz" => display::channel::JZ_JZ,
        "Jz Cz" => display::channel::JZ_CZ,
        "Jz hz" => display::channel::JZ_HZ,
        "PASSTHRU" => display::channel::PASSTHRU,
        other => panic!("unknown channel {other}"),
    }
}
