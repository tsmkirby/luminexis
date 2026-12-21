use lx_libraw::decoders::olympus::EquipmentLens;
use lx_libraw::decoders::panasonic::PanasonicMakerNotes;
use lx_libraw::decoders::{
    cr3::Cr3, fuji::Raf, minolta::Mrw, pentax::PentaxMakerNotes, phase_one::Iiq, x3f::X3f,
};
use lx_libraw::metadata::{CiffMetadata, TiffMetadata};
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 6
        || (args[1] != "tiff-metadata"
            && args[1] != "ciff-metadata"
            && args[1] != "pentax-metadata"
            && args[1] != "panasonic-metadata"
            && args[1] != "olympus-metadata"
            && args[1] != "phase-one-metadata"
            && args[1] != "exif-lens"
            && args[1] != "exif-capture"
            && args[1] != "x3f-metadata")
        || args[5] != "0"
    {
        return Err("usage: tiff_metadata MODE input output workers 0".into());
    }
    let input = std::fs::read(&args[2])?;
    if args[1] == "x3f-metadata" {
        let metadata = X3f::open(&input)?.metadata();
        let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
        writeln!(out, "X3F metadata 1")?;
        let readings = [
            metadata.iso_speed,
            metadata.shutter,
            metadata.aperture,
            metadata.focal_length,
            metadata.focal_length_in_35mm_format,
            metadata.sensor_temperature,
            metadata.minimum_focal_length,
            metadata.maximum_focal_length,
            metadata.maximum_aperture_at_current_focal_length,
            metadata.minimum_aperture_at_current_focal_length,
        ]
        .map(f32::to_le_bytes);
        let classification = [
            metadata.camera_mount as u16,
            metadata.camera_format as u16,
            metadata.lens_mount as u16,
            metadata.lens_format as u16,
        ]
        .map(u16::to_le_bytes);
        for (name, bytes) in [
            ("readings", readings.as_flattened()),
            ("timestamp", &metadata.timestamp.to_le_bytes()),
            ("BodySerial", metadata.body_serial.as_slice()),
            ("model2", metadata.white_balance_description.as_slice()),
            ("LensID", &metadata.lens_id.to_le_bytes()),
            ("classification", classification.as_flattened()),
        ] {
            writeln!(out, "x3f.{name} {}", bytes.len())?;
            out.write_all(bytes)?;
            writeln!(out)?;
        }
        return Ok(out.flush()?);
    }
    if args[1] == "phase-one-metadata" {
        let metadata = Iiq::open(&input)?.metadata();
        let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
        writeln!(out, "Phase One metadata 1")?;
        for (name, bytes) in [
            ("phaseone.Software", metadata.software.as_slice()),
            ("phaseone.SystemType", metadata.system_type.as_slice()),
            ("phaseone.FirmwareString", metadata.firmware.as_slice()),
            ("phaseone.SystemModel", metadata.system_model.as_slice()),
            (
                "common.SensorTemperature",
                &metadata.sensor_temperature.to_le_bytes(),
            ),
            (
                "common.SensorTemperature2",
                &metadata.sensor_temperature_2.to_le_bytes(),
            ),
        ] {
            writeln!(out, "{name} {}", bytes.len())?;
            out.write_all(bytes)?;
            writeln!(out)?;
        }
        return Ok(out.flush()?);
    }
    if args[1] == "olympus-metadata" {
        let lens = EquipmentLens::read(&input)?;
        let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
        writeln!(out, "OLYMPUS metadata 1")?;
        let mut write = |name, bytes: &[u8]| -> std::io::Result<()> {
            writeln!(out, "lens.{name} {}", bytes.len())?;
            out.write_all(bytes)?;
            writeln!(out)
        };
        write("LensID", &lens.id.to_le_bytes())?;
        write("LensMount", &lens.mount.to_le_bytes())?;
        write("LensFormat", &lens.format.to_le_bytes())?;
        write("LensSerial", &lens.serial)?;
        write("Lens", &lens.name)?;
        write("MinFocal", &lens.minimum_focal_length.to_le_bytes())?;
        write("MaxFocal", &lens.maximum_focal_length.to_le_bytes())?;
        write(
            "MaxAp4MinFocal",
            &lens.maximum_aperture_at_minimum_focal_length.to_le_bytes(),
        )?;
        write(
            "MaxAp4MaxFocal",
            &lens.maximum_aperture_at_maximum_focal_length.to_le_bytes(),
        )?;
        write(
            "MaxAp4CurFocal",
            &lens.maximum_aperture_at_current_focal_length.to_le_bytes(),
        )?;
        write("TeleconverterID", &lens.teleconverter_id.to_le_bytes())?;
        write("Teleconverter", &lens.teleconverter)?;
        write("Attachment", &lens.attachment)?;
        return Ok(out.flush()?);
    }
    if args[1] == "panasonic-metadata" {
        let note = PanasonicMakerNotes::read(&input)?;
        let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
        writeln!(out, "PANASONIC metadata 1")?;
        let mut write = |name, bytes: &[u8]| -> std::io::Result<()> {
            writeln!(out, "panasonic.{name} {}", bytes.len())?;
            out.write_all(bytes)?;
            writeln!(out)
        };
        write("Compression", &note.compression.to_le_bytes())?;
        write("BlackLevelDim", &note.black_level_dim.to_le_bytes())?;
        write(
            "BlackLevel",
            note.black_level.map(f32::to_le_bytes).as_flattened(),
        )?;
        write("Multishot", &note.multishot.to_le_bytes())?;
        write("gamma", &note.gamma.to_le_bytes())?;
        write(
            "HighISOMultiplier",
            note.high_iso_multiplier
                .map(i32::to_le_bytes)
                .as_flattened(),
        )?;
        write("FocusStepNear", &note.focus_step_near.to_le_bytes())?;
        write("FocusStepCount", &note.focus_step_count.to_le_bytes())?;
        write("ZoomPosition", &note.zoom_position.to_le_bytes())?;
        write("LensManufacturer", &note.lens_manufacturer.to_le_bytes())?;
        write("LensID", &note.lens_id.unwrap_or(u64::MAX).to_le_bytes())?;
        return Ok(out.flush()?);
    }
    if args[1] == "pentax-metadata" {
        let note = PentaxMakerNotes::read(&input)?;
        let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
        writeln!(out, "PENTAX metadata 1\npentax.values 44")?;
        for value in [
            u32::from(note.quality),
            u32::from(note.focus_mode),
            u32::from(note.focus_position),
            u32::from(note.af_point),
            u32::from(note.af_area),
            note.af_mask,
            u32::from(note.af_mask_version),
            u32::from(note.af_adjustment as u16),
            u32::from(note.metering_mode),
            u32::from(note.image_stabilization),
            u32::from(note.color_space),
        ] {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out, "\npentax.readings 12")?;
        for value in [
            note.camera_temperature,
            note.current_aperture,
            note.current_focal_length,
        ] {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out, "\npentax.drive 4")?;
        out.write_all(&note.drive)?;
        writeln!(out, "\npentax.range 4")?;
        out.write_all(&note.dynamic_range_expansion)?;
        writeln!(out, "\npentax.af 20")?;
        for value in [
            u32::from(note.secondary_focus_mode),
            u32::from(note.secondary_af_point),
            u32::from(note.af_point_mode),
            u32::from(note.multi_exposure),
            note.af_info.len() as u32,
        ] {
            out.write_all(&value.to_le_bytes())?;
        }
        for item in note.af_info {
            writeln!(out, "\naf_info.layout 8")?;
            out.write_all(&u32::from(item.tag).to_le_bytes())?;
            let order = if item.little_endian {
                0x4949u32
            } else {
                0x4d4d
            };
            out.write_all(&order.to_le_bytes())?;
            writeln!(out, "\naf_info.bytes {}", item.bytes.len())?;
            out.write_all(&item.bytes)?;
        }
        writeln!(out, "\npentax.wb 4096")?;
        for value in note.white_balance.into_iter().flatten() {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out, "\npentax.cct 1280")?;
        for value in note.white_balance_temperatures.into_iter().flatten() {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out, "\nlens.id 8")?;
        out.write_all(&note.lens.id.to_le_bytes())?;
        writeln!(out, "\nlens.values 24")?;
        for value in [
            note.lens.maximum_aperture_at_current_focal_length,
            note.lens.minimum_aperture_at_current_focal_length,
            note.lens.minimum_aperture_at_minimum_focal_length,
            note.lens.f_stops,
            note.lens.minimum_focus_distance,
            note.lens.focus_range_index,
        ] {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out)?;
        return Ok(out.flush()?);
    }
    if args[1] == "ciff-metadata" {
        let metadata = CiffMetadata::read(&input)?;
        let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
        writeln!(out, "CIFF metadata 1")?;
        for (name, value) in [
            ("artist", metadata.artist.as_slice()),
            ("firmware", metadata.firmware.as_slice()),
            ("body_serial", metadata.body_serial.as_bytes()),
        ] {
            writeln!(out, "ciff.{name} {}", value.len())?;
            out.write_all(value)?;
            writeln!(out)?;
        }
        writeln!(out, "ciff.values 32")?;
        for value in [
            metadata.iso_speed.to_bits(),
            metadata.shutter.to_bits(),
            metadata.aperture.to_bits(),
            metadata.focal_len.to_bits(),
            metadata.flash_used.to_bits(),
            metadata.canon_ev.to_bits(),
            metadata.shot_order,
            metadata
                .color_space
                .map_or(0, |color_space| color_space as u32),
        ] {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out)?;
        return Ok(out.flush()?);
    }
    let metadata = if args[1] == "exif-capture" && input.starts_with(b"FOVb") {
        X3f::open(&input)?;
        TiffMetadata::default()
    } else if input.starts_with(b"\0MRM") {
        Mrw::open(&input)?.standard_tiff_metadata()?
    } else if input.get(4..12) == Some(b"ftypcrx ") {
        Cr3::open(&input, 0)?.metadata.standard_tiff_metadata()?
    } else if input.starts_with(b"FUJIFILM") {
        Raf::standard_tiff_metadata(&input)?
    } else {
        TiffMetadata::read(&input)?
    };
    if args[1] == "exif-capture" {
        let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
        writeln!(out, "EXIF capture 1")?;
        let env = metadata.environment;
        let environment = [
            env.ambient_temperature,
            env.humidity,
            env.pressure,
            env.water_depth,
            env.acceleration,
            env.camera_elevation_angle,
        ]
        .map(f32::to_le_bytes);
        let identity = metadata.image_identity;
        for (name, bytes) in [
            ("exif.environment", environment.as_flattened()),
            ("color.ImageUniqueID", identity.image_unique_id.as_slice()),
            (
                "color.RawDataUniqueID",
                identity.raw_data_unique_id.as_slice(),
            ),
            (
                "color.OriginalRawFileName",
                identity.original_raw_file_name.as_slice(),
            ),
        ] {
            writeln!(out, "{name} {}", bytes.len())?;
            out.write_all(bytes)?;
            writeln!(out)?;
        }
        return Ok(out.flush()?);
    }
    if args[1] == "exif-lens" {
        let lens = metadata.lens;
        let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
        writeln!(out, "EXIF lens 1")?;
        writeln!(out, "lens.readings 36")?;
        for specification in [lens.specification, lens.dng_specification] {
            for reading in [
                specification.minimum_focal_length,
                specification.maximum_focal_length,
                specification.maximum_aperture_at_minimum_focal_length,
                specification.maximum_aperture_at_maximum_focal_length,
            ] {
                out.write_all(&reading.to_le_bytes())?;
            }
        }
        out.write_all(&lens.maximum_aperture.to_le_bytes())?;
        for (name, bytes) in [
            (
                "FocalLengthIn35mmFormat",
                lens.focal_length_in_35mm_format.to_le_bytes().as_slice(),
            ),
            ("LensMake", &lens.make),
            ("Lens", &lens.model),
            ("LensSerial", &lens.serial),
        ] {
            writeln!(out, "\nlens.{name} {}", bytes.len())?;
            out.write_all(bytes)?;
        }
        writeln!(out)?;
        return Ok(out.flush()?);
    }
    let gps = metadata.gps;
    let mut out = BufWriter::new(std::fs::File::create(&args[3])?);
    writeln!(out, "TIFF metadata 1")?;
    writeln!(out, "exif.colorspace 1")?;
    out.write_all(&[metadata.exif_color_space as u8])?;
    writeln!(out)?;
    for (name, values) in [
        ("latitude", gps.latitude.as_slice()),
        ("longitude", gps.longitude.as_slice()),
        ("timestamp", gps.timestamp.as_slice()),
        ("altitude", std::slice::from_ref(&gps.altitude)),
    ] {
        writeln!(out, "gps.{name} {}", values.len() * 4)?;
        for value in values {
            out.write_all(&value.to_le_bytes())?;
        }
        writeln!(out)?;
    }
    writeln!(out, "gps.flags 5")?;
    out.write_all(&[
        gps.altitude_ref,
        gps.latitude_ref,
        gps.longitude_ref,
        gps.status,
        u8::from(gps.parsed),
    ])?;
    writeln!(out)?;
    out.flush()?;
    Ok(())
}
