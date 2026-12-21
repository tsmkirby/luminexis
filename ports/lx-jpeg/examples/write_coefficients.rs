use lx_jpeg::{
    copy_critical_parameters, write_coefficients, ArithmeticConditioning, EncodeOptions, Marker,
    Progression, RestartInterval,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, output, optimize, arithmetic, restart, progressive, edit] = args.as_slice() else {
        return Err("expected INPUT OUTPUT OPTIMIZE ARITHMETIC RESTART PROGRESSIVE EDIT".into());
    };
    let jpeg = std::fs::read(input)?;
    let (params, image) = copy_critical_parameters(&jpeg, 4 * 1024 * 1024)?;
    let mut planes: Vec<_> = image.components.into_iter().collect();
    if edit == "1" {
        for (c, plane) in planes.iter_mut().enumerate() {
            for (y, row) in plane.blocks.chunks_exact_mut(plane.blocks_wide).enumerate() {
                for (x, block) in row.iter_mut().enumerate() {
                    *block = [0; 64];
                    block[0] = ((x * 13 + y * 17 + c * 11) % 101) as i16 - 50;
                    block[1] = ((x * 5 + y * 7 + c * 3) % 31) as i16 - 15;
                    block[63] = ((x * 7 + y * 5 + c * 13) % 17) as i16 - 8;
                }
            }
        }
    }
    let options = EncodeOptions {
        optimize_huffman: optimize == "1",
        arithmetic: (arithmetic == "1").then(ArithmeticConditioning::default),
        restart: RestartInterval::Rows(restart.parse()?),
        progression: if progressive == "1" {
            Progression::DefaultScript
        } else {
            Progression::Sequential
        },
        markers: &[Marker {
            code: 0xfe,
            payload: b"coefficient oracle",
        }],
        ..EncodeOptions::default()
    };
    let blocks = planes.into_iter().map(|plane| plane.blocks).collect();
    std::fs::write(output, write_coefficients(&params, blocks, &options)?)?;
    Ok(())
}
