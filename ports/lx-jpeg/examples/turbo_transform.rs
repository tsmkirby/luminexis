use lx_jpeg::turbojpeg::{
    transform, transform_buffer_size, TransformCrop, TransformRequest, TransformSettings,
};
use lx_jpeg::{Block, MarkerCopy, RestartInterval, Transform};
use std::io::{BufWriter, Write};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, output, profile, markers, restart, requests @ ..] = args.as_slice() else {
        return Err("expected INPUT OUTPUT PROFILE MARKERS RESTART [REQUEST...]".into());
    };
    let jpeg = std::fs::read(input)?;
    let icc = std::fs::read(profile)?;
    let operations = [
        Transform::None,
        Transform::FlipHorizontal,
        Transform::FlipVertical,
        Transform::Transpose,
        Transform::Transverse,
        Transform::Rotate90,
        Transform::Rotate180,
        Transform::Rotate270,
    ];
    let copy_markers = [
        MarkerCopy::None,
        MarkerCopy::Comments,
        MarkerCopy::All,
        MarkerCopy::AllExceptIcc,
        MarkerCopy::Icc,
    ][markers.parse::<usize>()?];
    let settings = TransformSettings {
        copy_markers,
        icc_profile: &icc,
        restart: RestartInterval::Rows(restart.parse()?),
        ..TransformSettings::default()
    };
    let mut batch = Vec::new();
    for request in requests {
        let values = request
            .split(',')
            .map(str::parse)
            .collect::<Result<Vec<u32>, _>>()?;
        let [op, flags, x, y, width, height, filter] = values.as_slice() else {
            return Err("expected OP,FLAGS,X,Y,W,H,FILTER".into());
        };
        batch.push(TransformRequest {
            operation: operations[*op as usize],
            perfect: flags & 1 != 0,
            trim: flags & 2 != 0,
            crop: (flags & 4 != 0).then_some(TransformCrop {
                x: *x,
                y: *y,
                width: *width,
                height: *height,
            }),
            grayscale: flags & 8 != 0,
            no_output: flags & 16 != 0,
            progressive: flags & 32 != 0,
            copy_none: flags & 64 != 0,
            arithmetic: flags & 128 != 0,
            optimize: flags & 256 != 0,
            filter: *filter != 0,
        });
    }
    let mut output = BufWriter::new(std::fs::File::create(output)?);
    for request in &batch {
        let size = transform_buffer_size(&jpeg, request, &settings).unwrap_or(0);
        output.write_all(&(size as u32).to_le_bytes())?;
    }
    let mut events = Vec::new();
    let mut filter = |blocks: &mut [Block],
                      array: lx_jpeg::turbojpeg::CoefficientRegion,
                      plane: lx_jpeg::turbojpeg::CoefficientRegion,
                      component: usize,
                      index: usize| {
        events.extend([array.y, array.width, plane.height, component, index].map(|v| v as u32));
        let checksum = blocks.iter().flatten().fold(0u32, |sum, &value| {
            sum.wrapping_mul(31).wrapping_add(value as u32)
        });
        events.push(checksum);
        for (x, block) in blocks.iter_mut().enumerate() {
            block[0] += (1 + component + index) as i16;
            block[1] = (x % 7) as i16 - 3;
        }
        Ok(())
    };
    let images = transform(&jpeg, &batch, &settings, Some(&mut filter))?;
    output.write_all(&(events.len() as u32).to_le_bytes())?;
    for word in events {
        output.write_all(&word.to_le_bytes())?;
    }
    for image in images {
        let bytes = image.as_deref().unwrap_or_default();
        output.write_all(&(bytes.len() as u32).to_le_bytes())?;
        output.write_all(bytes)?;
    }
    output.flush()?;
    Ok(())
}
