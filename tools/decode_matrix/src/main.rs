// Dump rawler 0.8.0 decode results for each RAW file as JSON (one line per file).
use serde_json::{json, Value};
use std::time::Instant;

fn rect(r: &Option<rawler::imgop::Rect>) -> Value {
    match r { Some(r) => json!([r.x(), r.y(), r.width(), r.height()]), None => Value::Null }
}

fn one(path: &str) -> Value {
    let name = std::path::Path::new(path).file_name().unwrap().to_string_lossy().to_string();
    let res = std::panic::catch_unwind(|| {
        let t = Instant::now();
        let r = rawler::decode_file(path).map_err(|e| format!("{e}"))?;
        let secs = t.elapsed().as_secs_f64();
        let cm: serde_json::Map<String, Value> = r.color_matrix.iter()
            .map(|(k, v)| (format!("{k:?}"), json!(v))).collect();
        let bl: Vec<f64> = r.blacklevel.levels.iter().map(|x| x.as_f32() as f64).collect();
        let (mn, mx, nz) = match &r.data {
            rawler::RawImageData::Integer(d) => {
                let (mut mn, mut mx, mut nz) = (u16::MAX, 0u16, 0usize);
                for &v in d.iter() { mn = mn.min(v); mx = mx.max(v); if v != 0 { nz += 1; } }
                (mn as f64, mx as f64, nz)
            }
            rawler::RawImageData::Float(_) => (0.0, 0.0, 1),
        };
        let exif_err;
        let exif = (|| {
            let src = rawler::rawsource::RawSource::new(std::path::Path::new(path)).ok()?;
            let d = rawler::get_decoder(&src).ok()?;
            d.raw_metadata(&src, &rawler::decoders::RawDecodeParams::default()).ok()
        })();
        exif_err = exif.is_none();
        let ex = exif.map(|m| json!({
            "exposure_bias": m.exif.exposure_bias.map(|b| format!("{}/{}", b.n, b.d)),
            "exposure_program": m.exif.exposure_program,
            "iso": m.exif.iso_speed, "orientation": m.exif.orientation,
        }));
        Ok::<Value, String>(json!({
            "file": name, "decoded": true, "decode_s": secs,
            "make": r.clean_make, "model": r.clean_model,
            "width": r.width, "height": r.height, "cpp": r.cpp, "bps": r.bps,
            "cfa": format!("{}", r.camera.cfa), "photometric": format!("{:?}", r.photometric),
            "black": bl, "black_dims": [r.blacklevel.width, r.blacklevel.height, r.blacklevel.cpp],
            "white": r.whitelevel.0.iter().map(|&w| w as f64).collect::<Vec<_>>(),
            "wb": r.wb_coeffs, "color_matrix": cm, "xyz_to_cam": r.xyz_to_cam,
            "crop": rect(&r.crop_area), "active": rect(&r.active_area),
            "orientation": format!("{:?}", r.orientation), "blackareas": r.blackareas.len(),
            "pixel_min": mn, "pixel_max": mx, "nonzero": nz, "npix": r.width * r.height * r.cpp,
            "exif": ex, "exif_failed": exif_err,
        }))
    });
    match res {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => json!({"file": name, "decoded": false, "error": e}),
        Err(_) => json!({"file": name, "decoded": false, "error": "PANIC"}),
    }
}

fn main() {
    for p in std::env::args().skip(1) {
        println!("{}", one(&p));
    }
}
