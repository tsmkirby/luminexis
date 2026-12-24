//! Print the XMP packet the native reader returns for a source.
fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    for path in std::env::args().skip(1) {
        let path = std::path::Path::new(&path);
        match lx_exiv2::read::xmp_packet(path) {
            Ok(Some(Some(packet))) => {
                println!("=== {path:?}: {} bytes", packet.len());
                println!("HEAD {:?}", &packet[..packet.len().min(200)]);
                let tail_start = packet.len().saturating_sub(200);
                println!("TAIL {:?}", &packet[tail_start..]);
                println!("nulls {} ws {}", packet.matches('\u{0}').count(),
                         packet.chars().filter(|c| c.is_whitespace()).count());
                match lx_library::ImportedXmp::parse(&packet) {
                    Ok(_) => println!("   parses"),
                    Err(error) => println!("   PARSE ERROR {error}"),
                }
            }
            other => println!("=== {path:?}: {other:?}"),
        }
    }
    Ok(())
}
