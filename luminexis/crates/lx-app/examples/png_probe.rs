//! Probe PNG encoder settings against darktable's file size for the same pixels.
use std::time::Instant;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = &args[0];
    let reference = &args[1];
    let bytes = std::fs::read(source)?;
    let target = std::fs::metadata(reference)?.len();
    println!("reference {target} bytes");
    // Reuse the decoder to get raw RGB8 pixels of the darktable PNG.
    let decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
    let mut reader = decoder.read_info()?;
    let mut pixels = vec![0; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut pixels)?;
    let (w, h, depth) = (frame.width, frame.height, frame.bit_depth);
    let data = pixels[..frame.buffer_size()].to_vec();
    println!("{w}x{h} depth {depth:?} source {} bytes", data.len());
    for (label, compression, filter, adaptive) in [
        ("fast+sub", png::Compression::Fast, png::FilterType::Sub, png::AdaptiveFilterType::NonAdaptive),
        ("L1+sub", png::Compression::Default, png::FilterType::Sub, png::AdaptiveFilterType::NonAdaptive),
        ("L3+sub", png::Compression::Default, png::FilterType::Sub, png::AdaptiveFilterType::NonAdaptive),
        ("L5+sub", png::Compression::Default, png::FilterType::Sub, png::AdaptiveFilterType::NonAdaptive),
        ("L5+adapt", png::Compression::Default, png::FilterType::Sub, png::AdaptiveFilterType::Adaptive),
        ("L6+sub", png::Compression::Default, png::FilterType::Sub, png::AdaptiveFilterType::NonAdaptive),
        ("L7+sub", png::Compression::Default, png::FilterType::Sub, png::AdaptiveFilterType::NonAdaptive),
        ("L9+sub", png::Compression::Default, png::FilterType::Sub, png::AdaptiveFilterType::NonAdaptive),
        ("best+sub", png::Compression::Best, png::FilterType::Sub, png::AdaptiveFilterType::NonAdaptive),
        ("best+adaptive", png::Compression::Best, png::FilterType::Sub, png::AdaptiveFilterType::Adaptive),
        ("default+paeth", png::Compression::Default, png::FilterType::Paeth, png::AdaptiveFilterType::NonAdaptive),
    ] {
        let started = Instant::now();
        let mut out = Vec::new();
        let mut info = png::Info::with_size(w, h);
        info.color_type = png::ColorType::Rgb;
        info.bit_depth = depth;
        let mut encoder = png::Encoder::with_info(&mut out, info)?;
        encoder.set_compression(compression);
        encoder.set_filter(filter);
        encoder.set_adaptive_filter(adaptive);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&data)?;
        writer.finish()?;
        println!("{label:18} {:>10} bytes  ratio {:.3}  {:?}",
                 out.len(), out.len() as f64 / target as f64, started.elapsed());
    }
    Ok(())
}
