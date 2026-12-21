use lx_jpeg::{BufferedDecoder, DecodeOptions, Marker, RestartAction};
use std::sync::Mutex;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [input, output, restart, replace_adobe] = args.as_slice() else {
        return Err("expected INPUT OUTPUT RESTART_ACTION REPLACE_ADOBE".into());
    };
    let action = match restart.as_str() {
        "0" => RestartAction::Default,
        "1" => RestartAction::Discard,
        "2" => RestartAction::LeaveUnread,
        "3" => RestartAction::ScanNext,
        _ => return Err("invalid restart policy".into()),
    };
    let data = std::fs::read(input)?;
    let events = Mutex::new(Vec::new());
    let mut decoder = BufferedDecoder::new(&data, DecodeOptions::default())?;
    decoder.save_marker(0xe0, 1)?;
    decoder.save_marker(0xe2, 3)?;
    decoder.save_marker(0xee, 1)?;
    decoder.save_marker(0xfe, 65535)?;
    decoder.save_marker(0xe1, 8)?;
    let callback = |marker: Marker<'_>| {
        let mut words = events.lock().unwrap();
        words.extend([u16::from(marker.code), marker.payload.len() as u16]);
        words.extend(marker.payload.iter().copied().map(u16::from));
        Ok(())
    };
    decoder.set_marker_processor(0xe1, callback)?;
    if replace_adobe == "1" {
        decoder.set_marker_processor(0xee, callback)?;
    }
    decoder.set_restart_resync(|mismatch| {
        events
            .lock()
            .unwrap()
            .extend([u16::from(mismatch.actual), u16::from(mismatch.expected)]);
        if action == RestartAction::ScanNext {
            match mismatch.actual {
                actual if actual == 0xd0 + mismatch.expected => RestartAction::Discard,
                0xd0..=0xd7 => RestartAction::ScanNext,
                _ => RestartAction::LeaveUnread,
            }
        } else {
            action
        }
    });
    while decoder.advance_scan()?.is_some() {}
    let mut words = events.lock().unwrap();
    words.push(0xffff);
    for saved in decoder.saved_markers() {
        words.extend([
            u16::from(saved.marker.code),
            saved.original_length as u16,
            saved.marker.payload.len() as u16,
        ]);
        words.extend(saved.marker.payload.iter().copied().map(u16::from));
    }
    words.push(0xffff);
    words.extend(decoder.render()?.samples);
    let bytes: Vec<_> = words.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(output, bytes)?;
    Ok(())
}
