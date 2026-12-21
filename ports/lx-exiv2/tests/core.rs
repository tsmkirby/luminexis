// SPDX-License-Identifier: GPL-2.0-or-later

use lx_exiv2::basicio::{BasicIo, MemIo, Position};
use lx_exiv2::iptc::{DecodeStatus, IptcData, IptcKey};

#[test]
fn memio_preserves_eof_on_exact_reads_and_failed_backward_seeks() {
    let mut io = MemIo::from_slice(b"ab");
    assert_eq!(io.read_buffer(2).unwrap(), b"ab");
    assert!(!io.eof());
    assert_eq!(io.get_byte().unwrap(), None);
    assert!(io.seek_offset(-1, Position::Beginning).is_err());
    assert!(io.eof());
    assert_eq!(io.tell().unwrap(), 2);
    io.put_byte(b'c').unwrap();
    assert!(io.eof());
    io.seek_offset(0, Position::Beginning).unwrap();
    assert!(!io.eof());
    assert_eq!(io.read_buffer(3).unwrap(), b"abc");
}

#[test]
fn transfer_resets_cursors_and_preserves_eof_flags() {
    let mut destination = MemIo::new();
    let mut source = MemIo::from_slice(b"ab");
    assert_eq!(source.read_buffer(3).unwrap(), b"ab");
    destination.transfer_mem(&mut source);
    assert_eq!(destination.tell().unwrap(), 0);
    assert_eq!(destination.as_slice(), b"ab");
    assert!(!destination.eof());
    assert_eq!(source.tell().unwrap(), 0);
    assert_eq!(source.size().unwrap(), 0);
    assert!(source.eof());
}

#[test]
fn iim_decode_keeps_prefix_and_replaces_previous_entries() {
    let mut data = IptcData::default();
    assert_eq!(
        data.decode(b"\x1c\x01\x5a\x00\x03\x1b%G"),
        DecodeStatus::Complete
    );
    assert_eq!(
        data.decode(b"\x1c\x02\x19\x00\x01a\x1c\x02\x19\x80\x05x"),
        DecodeStatus::InvalidLengthWidth
    );
    let [datum] = data.entries() else {
        panic!("expected one IPTC dataset")
    };
    assert_eq!(datum.key().to_string(), "Iptc.Application2.Keywords");
    assert_eq!(datum.as_bytes(), b"a");
}

#[test]
fn iim_numeric_key_names_resolve_and_negative_zero_hour_is_preserved() {
    let key: IptcKey = "Iptc.0x0002.0x003C".parse().unwrap();
    assert_eq!(key.to_string(), "Iptc.Application2.TimeCreated");
    let datum = lx_exiv2::iptc::IptcDatum::from_bytes(key, b"12:34:56-00:30");
    assert_eq!(datum.as_bytes(), b"123456-0030");
    assert_eq!(datum.printed().as_ref(), b"12:34:56-00:30");
}

#[test]
fn independent_native_streams_and_iim_data_are_thread_invariant() {
    fn process(seed: u8) -> (IptcData, Vec<u8>) {
        let fixture = [0x1c, 2, 25, 0, 3, seed, b'a', b'b'];
        let mut stream = MemIo::from_slice(&fixture);
        let mut bytes = [0; 8];
        stream.read_exact(&mut bytes).unwrap();
        let mut data = IptcData::default();
        assert_eq!(data.decode(&bytes), DecodeStatus::Complete);
        let encoded = data.encode().unwrap();
        (data, encoded)
    }

    let serial: Vec<_> = (0..8).map(process).collect();
    let parallel: Vec<_> = std::thread::scope(|scope| {
        let tasks: Vec<_> = (0..8)
            .map(|seed| scope.spawn(move || process(seed)))
            .collect();
        tasks.into_iter().map(|task| task.join().unwrap()).collect()
    });
    assert_eq!(serial, parallel);
}
