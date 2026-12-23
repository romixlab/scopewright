//! Frames that defmt 1.2.0 itself wrote, with the symbols of the program that did: `tests/data/defmt/README.md`.

use sw_log::firmware::Firmware;
use sw_log::lines::{Level, What};

const APP: &[u8] = include_bytes!("../data/defmt/app.elf");
const FRAMES: &[u8] = include_bytes!("../data/defmt/frames.bin");

#[test]
fn what_defmt_wrote_is_read_as_the_program_logged_it() {
    let seven = r#"S { x: 7, name: "seven", list: [1, 2, 3], o: Some(-5) }"#;
    let logged = [
        (Some(Level::Info), "hello 42 world".to_owned()),
        (Some(Level::Warn), format!("list [1, 2, 3] [{seven}, {seven}] [0x01, 0xff]")),
        (Some(Level::Error), format!("enums A B {{ s: {seven} }} C(Err(true))")),
        (Some(Level::Debug), "flags A | C (empty)".to_owned()),
        (Some(Level::Trace), "own [M|0x1+1, M|0x2+2] D(1.5)".to_owned()),
        (None, "bits 10 10001 0.1 é 9 true".to_owned()),
        (Some(Level::Info), r#"istr a|{b time 2021-04-20T09:23:44.804Z ascii b"Hi\n""#.to_owned()),
        (Some(Level::Info), r#"tuple (1, -2) unit () str "q\"""#.to_owned()),
    ];
    let expected: Vec<_> = logged
        .into_iter()
        .map(|(level, text)| (Some("0.001500".to_owned()), What::Message { level, text }))
        .collect();
    let firmware = Firmware::parse("app.elf", APP).expect("the file is read");
    assert_eq!(firmware.read(FRAMES), expected);
}
