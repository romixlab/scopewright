//! Session files of sigrok, read by the reader of the app.

use crate::made::{LOGIC, METADATA, deflated, session, stored, volts as volts_made, zip};
use crate::recorded::{labels, left_out, levels, names, notes, period, read, refused, track, unit, volts};
use std::io::{Cursor, Write as _};
use sw_captures::SIGROK;
use sw_items::logic::LOGIC_MARK_LABEL;

const NAME: &str = "i2c.sr";
/// Channels 1 and 3, which are switched on.
const LANE: &str = "logic:1,3";

#[test]
fn a_session_file_gives_its_channels_with_names_rate_and_volts() {
    let whole = read(SIGROK, NAME, &session()).expect("it reads");
    assert_eq!(labels(&whole), [LANE, LOGIC_MARK_LABEL, "VCC"]);
    assert_eq!(
        levels(&whole, LANE, 2),
        [(0, "10 01 11 00 00".to_owned())],
        "both chunks, without what is switched off"
    );
    assert_eq!(period(&whole, LANE), (1_000, 1), "1 MHz");
    assert_eq!(names(&whole), (vec![(1, "SDA".to_owned()), (3, "SCL".to_owned())], (0, 5_000)));
    assert_eq!(volts(&whole, "VCC"), [(0, vec![3.25, 3.5, 0.0, -1.5, 5.0])]);
    assert_eq!(unit(&whole, "VCC").as_deref(), Some("units::Volt"));
    assert_eq!((left_out(&whole), notes(&whole)), (vec![], vec![]));
}

/// A file as another program packs it: packed for real, in many steps.
#[test]
fn a_long_packed_file_is_read_whole() {
    let samples: Vec<u8> = (0..1_000_000_u32).map(|k| (k / 1_000 % 2) as u8 * 2).collect();
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let metadata = "[device 1]\ncapturefile=logic-1\nsamplerate=24 MHz\nprobe2=CLK\nunitsize=1\n";
    for (name, bytes) in [("version", &b"2"[..]), ("metadata", metadata.as_bytes()), ("logic-1", &samples)] {
        writer.start_file(name, options).expect("a part");
        writer.write_all(bytes).expect("its bytes");
    }
    let file = writer.finish().expect("a file").into_inner();
    assert!(file.len() < samples.len() / 10, "it is packed");
    let whole = read(SIGROK, NAME, &file).expect("it reads");
    let read = levels(&whole, "logic:1", 1);
    let made: Vec<&str> = samples.iter().map(|sample| if *sample == 2 { "1" } else { "0" }).collect();
    assert!(read == [(0, made.join(" "))], "other levels");
    assert_eq!(period(&whole, "logic:1"), (125, 3));
}

#[test]
fn a_damaged_chunk_is_a_gap_and_the_others_stay() {
    let volts = volts_made();
    let mut file = zip(&[
        stored("version", b"2"),
        stored("metadata", METADATA.as_bytes()),
        deflated("logic-1-1", LOGIC[0]),
        stored("logic-1-2", LOGIC[1]),
        stored("analog-1-5-1", &volts),
    ]);
    // a block of deflate of a kind that there is none of
    let name = b"logic-1-1";
    let at = file.windows(name.len()).position(|bytes| bytes == name).expect("the chunk") + name.len();
    file[at] = 0b111;
    let whole = read(SIGROK, NAME, &file).expect("it reads");
    assert_eq!(track(&whole, LANE).gaps, [(0, 3)]);
    assert_eq!(levels(&whole, LANE, 2), [(3_000, "00 00".to_owned())], "the time of the others holds");
    assert_eq!(left_out(&whole).len(), 1, "{:?}", left_out(&whole));
    assert!(left_out(&whole)[0].starts_with("logic-1-1 is not read to its end"), "{:?}", left_out(&whole));
}

#[test]
fn a_wrong_checksum_and_a_hole_in_the_chunks_are_told() {
    let parts = [
        stored("version", b"2"),
        stored("metadata", b"[device 1]\ncapturefile=logic-1\nprobe1=A\nunitsize=1\n"),
        stored("logic-1-1", &[1, 0, 1]),
        stored("logic-1-3", &[1, 1, 1]),
    ];
    let mut file = zip(&parts);
    let name = b"logic-1-1";
    let at = file.windows(name.len()).position(|bytes| bytes == name).expect("the chunk") + name.len();
    file[at] = 0;
    let whole = read(SIGROK, NAME, &file).expect("it reads");
    assert_eq!(levels(&whole, "logic:0", 1), [(0, "0 0 1".to_owned())]);
    assert!(left_out(&whole)[0].starts_with("logic-1-2 is missing"), "{:?}", left_out(&whole));
    let notes = notes(&whole);
    assert!(notes.iter().any(|note| note.contains("does not say its rate")), "{notes:?}");
    assert!(notes.iter().any(|note| note.starts_with("The checksum of logic-1-1")), "{notes:?}");
}

#[test]
fn what_is_no_session_file_is_refused_with_the_reason() {
    let whole = session();
    let of = |version: &[u8], metadata: &str| zip(&[stored("version", version), stored("metadata", metadata.as_bytes())]);
    for (file, why) in [
        (of(b"1", METADATA), "version"),
        (of(b"2", METADATA), "it has no samples"),
        (of(b"2", "[global]\n"), "It is no capture of sigrok"),
        (zip(&[stored("version", b"2")]), "it has no part called metadata"),
        (whole[..whole.len() - 30].to_vec(), "no whole ZIP file"),
        (b"PK\x03\x04".to_vec(), "no whole ZIP file"),
    ] {
        let refused = refused(SIGROK, NAME, &file);
        assert!(refused.contains(why), "{why}: {refused}");
    }
}

/// A few bytes that a file says unpack to more than it may have are not unpacked.
#[test]
fn a_part_that_claims_too_much_is_refused() {
    let long = "x".repeat(60_000);
    let parts: Vec<(String, &[u8])> = (1..=4).map(|number| (format!("logic-1-{number}"), long.as_bytes())).collect();
    let mut all = vec![stored("version", b"2"), stored("metadata", METADATA.as_bytes())];
    all.extend(parts.iter().map(|(name, bytes)| stored(name, bytes)));
    let mut file = zip(&all);
    // the last entry of the directory says that it unpacks to 4 GiB - 2
    let entry = file.windows(4).rposition(|bytes| bytes == b"PK\x01\x02").expect("an entry");
    file[entry + 24..entry + 28].copy_from_slice(&0xFFFF_FFFE_u32.to_le_bytes());
    let whole = read(SIGROK, NAME, &file).expect("it reads");
    assert_eq!(left_out(&whole).len(), 1, "{:?}", left_out(&whole));
    let lane = track(&whole, LANE);
    let given: u64 = lane.samples.iter().map(|stretch| stretch.values.len() as u64 / 2).sum();
    assert_eq!(given, 240_000, "the samples that are there");
}
