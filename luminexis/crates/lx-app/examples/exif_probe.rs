//! Print the size of the export EXIF packet for one source, without encoding.
use lx_app::export::{Metadata, Settings};
use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let source = Path::new(&args[0]);
    let settings = Settings::default();
    let metadata = Metadata::default();
    let exif = lx_app::export::debug_exif_packet(source, &settings, &metadata, 1, 1);
    match exif {
        Some(packet) => println!("packet {} bytes", packet.len()),
        None => println!("no packet"),
    }
    Ok(())
}
