use lx_libraw::decoders::cr3::{
    Color, Cr3, Identification, Raw2ImageOptions, Sizes, Thumbnail, ThumbnailError,
};
use lx_libraw::Error;
use std::error::Error as StdError;
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};

fn record(out: &mut impl Write, name: &str, bytes: &[u8]) -> io::Result<()> {
    writeln!(out, "{name} {}", bytes.len())?;
    out.write_all(bytes)?;
    out.write_all(b"\n")
}

macro_rules! fields {
    ($out:expr, $path:expr, $($field:literal => $value:expr),+ $(,)?) => {
        $(record($out, &format!("{}.{}", $path, $field), &$value.to_le_bytes())?;)+
    };
}

fn sizes(out: &mut impl Write, path: &str, s: Sizes) -> io::Result<()> {
    let g = s.bayer;
    fields!(out, path,
        "raw_height" => g.raw_height, "raw_width" => g.raw_width,
        "height" => g.height, "width" => g.width,
        "top_margin" => g.top_margin, "left_margin" => g.left_margin,
        "iheight" => s.iheight, "iwidth" => s.iwidth, "raw_pitch" => g.pitch_bytes,
        "pixel_aspect" => s.pixel_aspect, "flip" => s.flip,
    );
    let mask: Vec<_> = s
        .mask
        .into_iter()
        .flatten()
        .flat_map(i32::to_le_bytes)
        .collect();
    record(out, &format!("{path}.mask"), &mask)?;
    fields!(out, path, "raw_aspect" => s.raw_aspect);
    for (index, crop) in s.inset_crops.into_iter().enumerate() {
        fields!(out, format!("{path}.raw_inset_crops[{index}]"),
            "cleft" => crop.left, "ctop" => crop.top,
            "cwidth" => crop.width, "cheight" => crop.height,
        );
    }
    Ok(())
}

fn color(out: &mut impl Write, path: &str, c: &Color) -> io::Result<()> {
    macro_rules! array {
        ($name:literal, $iter:expr, $ty:ident) => {
            let bytes: Vec<_> = $iter.flat_map($ty::to_le_bytes).collect();
            record(out, &format!("{path}.{}", $name), &bytes)?;
        };
    }
    array!("cam_mul", c.cam_mul.into_iter(), f32);
    array!("pre_mul", c.pre_mul.into_iter(), f32);
    array!("rgb_cam", c.rgb_cam.into_iter().flatten(), f32);
    array!("cam_xyz", c.cam_xyz.into_iter().flatten(), f32);
    fields!(out, path, "black" => c.black);
    array!("cblack", c.cblack.into_iter(), u32);
    array!("black_stat", c.black_stat.into_iter(), u32);
    fields!(out, path, "maximum" => c.maximum);
    array!("linear_max", c.linear_max.into_iter(), i32);
    fields!(out, path, "raw_bps" => c.raw_bps);
    array!("WB_Coeffs", c.wb_coeffs.into_iter().flatten(), i32);
    array!("WBCT_Coeffs", c.wbct_coeffs.into_iter().flatten(), f32);
    Ok(())
}

fn idata(out: &mut impl Write, path: &str, id: &Identification<'_>) -> io::Result<()> {
    record(out, &format!("{path}.guard"), &id.guard)?;
    for (name, value) in [
        ("make", id.make.as_bytes()),
        ("model", id.model_storage.as_slice()),
        ("software", &id.software),
        ("normalized_make", id.normalized_make.as_bytes()),
        ("normalized_model", id.normalized_model.as_bytes()),
    ] {
        let mut storage = [0; 64];
        let len = value.len().min(storage.len());
        storage[..len].copy_from_slice(&value[..len]);
        record(out, &format!("{path}.{name}"), &storage)?;
    }
    fields!(out, path,
        "maker_index" => id.maker_index, "raw_count" => id.raw_count,
        "dng_version" => id.dng_version, "is_foveon" => id.is_foveon,
        "colors" => id.colors, "filters" => id.filters,
    );
    record(out, &format!("{path}.xtrans"), id.xtrans.as_flattened())?;
    record(
        out,
        &format!("{path}.xtrans_abs"),
        id.xtrans_abs.as_flattened(),
    )?;
    record(out, &format!("{path}.cdesc"), &id.cdesc)?;
    fields!(out, path, "xmplen" => id.xmplen);
    let xmp = id
        .xmp
        .map_or_else(Vec::new, |payload| [payload, b"\0"].concat());
    record(out, &format!("{path}.xmpdata"), &xmp)
}

fn pixels(
    out: &mut impl Write,
    name: &str,
    count: usize,
    samples: impl Iterator<Item = u16>,
) -> io::Result<()> {
    writeln!(out, "{name} {}", count * 2)?;
    for sample in samples {
        out.write_all(&sample.to_le_bytes())?;
    }
    out.write_all(b"\n")
}

fn preview(
    out: &mut impl Write,
    index: i32,
    thumbnail: Result<&Thumbnail<'_>, ThumbnailError>,
) -> io::Result<()> {
    match thumbnail {
        Ok(thumbnail) => record(
            out,
            &format!(
                "preview.{index}.0.{}.{}.{}.{}",
                thumbnail.format as u8, thumbnail.width, thumbnail.height, thumbnail.colors
            ),
            &thumbnail.bytes,
        ),
        Err(error) => record(out, &format!("preview.{index}.{}", error as i8), &[]),
    }
}

fn main() -> Result<(), Box<dyn StdError>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 6 || args[1] != "cr3-import" {
        return Err("usage: cr3_import cr3-import input output workers shot_select".into());
    }
    let workers = args[4].to_str().ok_or("invalid workers")?.parse()?;
    let shot_select = args[5].to_str().ok_or("invalid shot")?.parse()?;
    let data = fs::read(&args[2])?;
    let mut out = BufWriter::new(File::create(&args[3])?);
    writeln!(out, "CR3 import 1")?;
    let opened = Cr3::open(&data, shot_select)?;
    fields!(&mut out, "status", "open" => 0_i32);
    sizes(&mut out, "open.sizes", opened.sizes)?;
    idata(&mut out, "open.idata", &opened.idata)?;
    color(&mut out, "open.color", &opened.color)?;
    let canon = &opened.canon_color;
    fields!(&mut out, "canon",
        "ColorDataVer" => canon.version,
        "ColorDataSubVer" => canon.subversion,
        "AverageBlackLevel" => canon.average_black,
    );
    let black: Vec<_> = canon
        .channel_black
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    record(&mut out, "canon.ChannelBlackLevel", &black)?;
    fields!(&mut out, "canon",
        "NormalWhiteLevel" => canon.normal_white,
        "SpecularWhiteLevel" => canon.specular_white,
        "SensorWidth" => opened.canon_sensor.width,
        "SensorHeight" => opened.canon_sensor.height,
    );
    let [left, top, right, bottom] = opened.canon_sensor.default_crop.unwrap_or([u16::MAX; 4]);
    fields!(&mut out, "canon.DefaultCropAbsolute", "t" => top, "l" => left, "b" => bottom, "r" => right);
    let settings = &opened.canon_settings;
    fields!(&mut out, "canon",
        "Quality" => settings.quality, "RecordMode" => settings.record_mode,
        "SRAWQuality" => settings.sraw_quality, "wbi" => settings.wb_index,
    );
    let gain: Vec<_> = settings
        .iso_gain
        .into_iter()
        .flat_map(i16::to_le_bytes)
        .collect();
    record(&mut out, "canon.ISOgain", &gain)?;
    fields!(&mut out, "canon",
        "RF_lensID" => settings.rf_lens_id, "AutoLightingOptimizer" => settings.auto_lighting_optimizer,
        "HighlightTonePriority" => settings.highlight_tone_priority, "CanonLog" => settings.log,
    );
    let multishot: Vec<_> = settings
        .multishot
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect();
    record(&mut out, "canon.multishot", &multishot)?;
    fields!(&mut out, "canon",
        "AFMicroAdjMode" => settings.af_micro_adjustment_mode, "AFMicroAdjValue" => settings.af_micro_adjustment,
    );
    let shooting = &opened.shootinginfo;
    fields!(&mut out, "shooting",
        "DriveMode" => shooting.drive_mode, "FocusMode" => shooting.focus_mode,
        "MeteringMode" => shooting.metering_mode, "AFPoint" => shooting.af_point,
        "ExposureMode" => shooting.exposure_mode, "ExposureProgram" => shooting.exposure_program,
        "ImageStabilization" => shooting.image_stabilization,
    );
    record(&mut out, "shooting.BodySerial", &shooting.body_serial)?;
    record(
        &mut out,
        "shooting.InternalBodySerial",
        &shooting.internal_body_serial,
    )?;
    let lens = &opened.lens;
    record(&mut out, "lens.LensMake", &lens.make)?;
    record(&mut out, "lens.Lens", &lens.model)?;
    record(&mut out, "lens.LensSerial", &lens.serial)?;
    fields!(&mut out, "lens",
        "FocalLengthIn35mmFormat" => lens.focal_length_35mm,
        "MinFocal" => lens.specification[0], "MaxFocal" => lens.specification[1],
        "MaxAp4MinFocal" => lens.specification[2], "MaxAp4MaxFocal" => lens.specification[3],
        "EXIF_MaxAp" => lens.exif_max_aperture,
    );
    record(&mut out, "lens.makernotes.Lens", &lens.canon_model)?;
    fields!(&mut out, "lens.makernotes",
        "FocalType" => lens.focal_type, "FocalUnits" => lens.focal_units,
        "MinFocal" => lens.min_focal, "MaxFocal" => lens.max_focal, "CurFocal" => lens.current_focal,
        "MaxAp" => lens.max_aperture, "MinAp" => lens.min_aperture, "CurAp" => lens.current_aperture,
    );
    let other = &opened.other;
    fields!(&mut out, "other",
        "iso_speed" => other.exposure.iso, "shutter" => other.exposure.shutter,
        "aperture" => other.exposure.aperture, "focal_len" => other.exposure.focal_length,
        "shot_order" => other.shot_order,
    );
    record(&mut out, "other.desc", &other.description)?;
    record(&mut out, "other.artist", &other.artist)?;
    let unpacked = match opened.unpack(workers) {
        Err(Error::NonexistentImage) => {
            fields!(&mut out, "status", "unpack" => -3_i32);
            return Ok(out.flush()?);
        }
        result => result?,
    };
    fields!(&mut out, "status", "unpack" => 0_i32);
    sizes(&mut out, "rawdata.sizes", unpacked.sizes)?;
    idata(&mut out, "rawdata.iparams", &unpacked.idata)?;
    color(&mut out, "rawdata.color", &unpacked.color)?;
    pixels(
        &mut out,
        "pixels.u16x1",
        unpacked.mosaic.pixels.len(),
        unpacked.mosaic.pixels.iter().copied(),
    )?;
    for (path, options) in [
        ("raw2image", Raw2ImageOptions::default()),
        (
            "raw2image_half",
            Raw2ImageOptions {
                half_size: true,
                user_flip: Some(90),
                ..Raw2ImageOptions::default()
            },
        ),
    ] {
        let (updated, image) = unpacked.raw2image(options, workers)?;
        record(&mut out, &format!("status.{path}"), &0_i32.to_le_bytes())?;
        sizes(&mut out, path, updated)?;
        pixels(
            &mut out,
            &format!("{path}.u16x4"),
            image.pixels.len() * 4,
            image.pixels.into_iter().flatten(),
        )?;
    }
    let mut crop = unpacked.sizes;
    let selected = crop.adjust_to_inset_crop(3, 0.5) as i32;
    fields!(&mut out, "crop", "selected" => selected);
    fields!(&mut out, "status", "oriented_sizes" => 0_i32);
    let options = Raw2ImageOptions {
        half_size: true,
        user_flip: Some(90),
        ..Raw2ImageOptions::default()
    };
    sizes(&mut out, "oriented_sizes", crop.oriented_sizes(options))?;

    let mut session = opened.metadata.thumbnail_session();
    preview(&mut out, -1, session.unpack())?;
    preview(&mut out, -2, session.unpack())?;
    preview(&mut out, -3, session.unpack_index(8))?;
    preview(&mut out, -4, session.unpack_index(0))?;
    for i in 0..opened.metadata.previews.len() {
        preview(&mut out, i as i32, session.unpack_index(i))?;
    }
    preview(&mut out, -5, session.unpack())?;
    Ok(out.flush()?)
}
