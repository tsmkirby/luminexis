//! Renders real photos on the CPU with strong Mixer brightness edits at several effect radii and prints a hash of
//! each picture, so that two builds can be compared bit for bit (P8-48).
//! mixer_radius PHOTO...
use lx_pipe::{raw_input::open, raw_prefix};
use sha2::{Digest, Sha256};
use std::{path::Path, time::Instant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    for path in std::env::args().skip(1) {
        let path = Path::new(&path);
        let source = open(path, 32)?;
        for radius in [1.0, 2.0, 4.0, 8.0, 32.0] {
            let mut edit = source.history(Default::default())?;
            edit.add_module("colorequal")?;
            edit.set_enabled("colorequal", true)?;
            for (field, value) in [
                ("use_filter", 1.0), ("param_size", radius), ("bright_red", 1.4), ("bright_orange", 0.6), ("bright_yellow", 1.4),
                ("bright_green", 0.6), ("bright_blue", 1.5), ("sat_green", 1.3), ("hue_blue", 20.0),
            ] {
                edit.set_param("colorequal", field, value)?;
            }
            edit.add_module("finalscale")?;
            edit.set_enabled("finalscale", true)?;
            for long in [1920.0, 0.0] {
                let roi = |w: u32, h: u32| {
                    let scale = if long > 0.0 { long / f64::from(w.max(h)) } else { 1.0 };
                    Ok(lx_op_finalscale::Roi::new(0, 0, (f64::from(w) * scale) as i32, (f64::from(h) * scale) as i32, scale as f32))
                };
                let start = Instant::now();
                let lab = raw_prefix::render_export_lab_with_resize_policy(&source, &edit, roi, true)?;
                let ms = start.elapsed().as_millis();
                let hash = Sha256::digest(bytemuck::cast_slice::<f32, u8>(&lab.data));
                println!("PICTURE\t{}\tradius {radius}\t{}x{}\t{hash:x}\t{ms}", path.file_stem().unwrap().to_string_lossy(), lab.w, lab.h);
                if let Some(dir) = std::env::var_os("LX_MIXER_FRAMES").filter(|_| radius == 1.0) {
                    let name = format!("{}-{}.f32", path.file_stem().unwrap().to_string_lossy(), lab.w);
                    std::fs::write(Path::new(&dir).join(name), bytemuck::cast_slice::<f32, u8>(&lab.data))?;
                }
            }
        }
    }
    Ok(())
}
