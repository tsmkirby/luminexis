use lx_jpeg::{
    calc_jpeg_dimensions, calc_output_dimensions, core_output_dimensions, ColorSpace, DecodeOptions,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args[0] == "compress" {
        let d = calc_jpeg_dimensions(args[1].parse()?, args[2].parse()?, args[3] == "1");
        println!("{} {} {} {}", d.width, d.height, d.data_unit, d.data_unit);
        return Ok(());
    }
    let jpeg = std::fs::read(&args[1])?;
    let scale_num = args[2].parse()?;
    let scale_denom = args[3].parse()?;
    let core = if args[0] == "core" {
        core_output_dimensions(&jpeg, scale_num, scale_denom)?
    } else {
        let color_space = match args[4].as_str() {
            "-1" => ColorSpace::Default,
            "0" => ColorSpace::Unknown,
            "1" => ColorSpace::Gray,
            "2" => ColorSpace::Rgb,
            "3" => ColorSpace::YCbCr,
            "4" => ColorSpace::Cmyk,
            "5" => ColorSpace::Ycck,
            "7" => ColorSpace::Rgbx,
            "11" => ColorSpace::Rgba,
            "16" => ColorSpace::Rgb565,
            _ => panic!("unrecognized color space"),
        };
        let d = calc_output_dimensions(
            &jpeg,
            DecodeOptions {
                scale_num,
                scale_denom,
                color_space,
                fancy_upsampling: args[5] == "1",
                desired_colors: (args[6] == "1").then_some(256),
                ..DecodeOptions::default()
            },
        )?;
        println!(
            "{} {} {}",
            d.color_components, d.output_components, d.recommended_buffer_height
        );
        d.core
    };
    let size = core.min_samples_per_block;
    println!("{} {} {size} {size}", core.width, core.height);
    for c in core.components {
        let size = c.samples_per_block;
        println!(
            "{size} {size} {} {}",
            c.downsampled_width, c.downsampled_height
        );
    }
    Ok(())
}
