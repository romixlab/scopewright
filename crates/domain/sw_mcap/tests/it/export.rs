//! What the export writes, read back by the reader and, for the metadata, in the bytes of the file.

use crate::recorded::{frames, labels, left_out, lines, numbers, quantities, read, starts_at, states};
use eventfull_export_module::Cell;
use eventfull_export_module::Module;
use eventfull_export_module::api::{Kind, Stored, ValuesOwned};
use eventfull_export_module::settings::OriginSettings;
use eventfull_export_testkit::{
    Recorded, Table, bus, channel, check, check_module, column, every_kind, order, pins, samples, with, written,
};
use sw_mcap::McapFormat;
use ww_can_bus::{CanId, FrameKind};

fn module() -> Module {
    Module::new("test.mcap", "MCAP", "1.0.0", "MIT").format(McapFormat)
}

/// `source` as a file.
macro_rules! export {
    ($source:expr) => {{
        let module = module();
        written(&module, &order(&module, "mcap", "Test"), $source)
    }};
}

/// Whether `file` has `text`, as its metadata records have theirs.
fn has(file: &[u8], text: &str) -> bool {
    file.windows(text.len()).any(|bytes| bytes == text.as_bytes())
}

/// Two channels at 1 kHz: two frames, five that were not recorded, one frame.
fn clip() -> Recorded {
    let channels = vec![channel("Left", "V"), channel("Right side", "V")];
    let blocks = vec![(0, ValuesOwned::I16(vec![1, 2, 3, 4])), (5, ValuesOwned::I16(vec![5, 6]))];
    samples(channels, Stored::I16, 1_000, blocks)
}

/// Three lines of a log, the last with a level that no viewer knows.
fn log() -> Table<'static> {
    let text = Kind::Text { chars_max: None };
    let columns = vec![
        column("Time", "", Kind::Time),
        column("Severity", "", text),
        column("Target", "", text),
        column("Message", "", text),
    ];
    let line = |at, level, target, message| vec![Cell::Time(at), Cell::Text(level), Cell::Text(target), Cell::Text(message)];
    let rows = vec![
        line(1_000_000, "info", "app", "started"),
        line(1_000_500, "warn", "app::io", "slow"),
        line(2_000_000, "odd", "", "what"),
    ];
    Table::new(columns, rows)
}

#[test]
fn the_format_keeps_the_contract() {
    check_module(&module());
}

#[test]
fn rows_are_messages_with_a_field_for_each_column() {
    let whole = read(&export!(every_kind())).expect("it reads");
    assert_eq!(starts_at(&whole), Some(1_763_200_001_000_000_000), "the time is the wall time of the first row");
    let second = 250_001_000;
    assert_eq!(numbers(&whole, "Table.Mean"), [(0, 0.1), (second, 5e-324)], "NaN is no value");
    let frames: Vec<_> = numbers(&whole, "Table.Frame").into_iter().map(|(at, _)| at).collect();
    assert_eq!(frames, [0, second], "a whole number that was not recorded is absent");
    assert_eq!(quantities(&whole, "Table.Voltage").first(), Some(&(0, "3.3 V".to_owned())));
    assert_eq!(states(&whole, "Table.Ack"), [(0, "true".to_owned()), (second, "false".to_owned())]);
    assert_eq!(states(&whole, "Table.Note").first(), Some(&(0, "plain".to_owned())));
    let left = left_out(&whole);
    assert!(left.iter().any(|text| text.contains("Table.Data") && text.contains("bytes")), "{left:?}");
}

#[test]
fn what_is_not_kept_is_said_before_and_after() {
    let module = module();
    let order = order(&module, "mcap", "Test");
    let verdict = check(&module, &order, every_kind()).expect("it is taken");
    let said: Vec<_> = verdict.losses.iter().map(|loss| loss.text.as_str()).collect();
    assert!(said.iter().any(|text| text.contains("digits")), "20 digits are rounded: {said:?}");
    let without = with(order, &OriginSettings { facts: false });
    let verdict = check(&module, &without, every_kind()).expect("it is taken");
    assert!(verdict.losses.iter().any(|loss| loss.text.contains("facts")), "{:?}", verdict.losses);
    assert!(!has(&written(&module, &without, every_kind()), "scopewright.facts"));
    let timeless = Table::new(vec![column("Gain", "dB", Kind::F64)], vec![vec![Cell::F64(1.0)]]);
    assert!(check(&module, &without, timeless).is_err(), "rows without a time are no messages");
}

#[test]
fn log_lines_are_those_of_foxglove() {
    let file = export!(log());
    assert!(has(&file, "foxglove.Log"));
    let whole = read(&file).expect("it reads");
    assert_eq!(
        lines(&whole, "Table"),
        [
            (0, "started level=INFO message=started name=app".to_owned()),
            (500_000, "slow level=WARNING message=slow name=app::io".to_owned()),
            (1_000_000_000, "what level=UNKNOWN message=what".to_owned()),
        ]
    );
}

#[test]
fn can_frames_read_back_as_they_were() {
    let whole = read(&export!(bus())).expect("it reads");
    assert_eq!(labels(&whole), ["Body CAN", "can0"], "a channel for each bus");
    let can0 = frames(&whole, "can0");
    let times: Vec<_> = can0.iter().map(|(at, _)| *at).collect();
    assert_eq!(times, [0, 250_001, 500_000, 2_000_000_000], "to the nanosecond");
    let ids: Vec<_> = can0.iter().map(|(_, item)| item.frame.id).collect();
    let standard = |id| CanId::standard(id).expect("11 bits");
    let long = CanId::extended(0x18da_f110).expect("29 bits");
    assert_eq!(ids, [standard(0x123), long, standard(0x7ff), standard(0x100)]);
    let kinds: Vec<_> = can0.iter().map(|(_, item)| (item.frame.kind, item.frame.data.to_vec().len())).collect();
    assert!(matches!(
        kinds.as_slice(),
        [
            (FrameKind::Data, 3),
            (FrameKind::Data, 8),
            (FrameKind::Remote { .. }, 0),
            (FrameKind::Fd { brs: false, esi: false }, 64)
        ]
    ));
    let body = frames(&whole, "Body CAN");
    assert_eq!(body.last().map(|(_, item)| item.frame.kind), Some(FrameKind::Fd { brs: true, esi: true }));
    let notes: Vec<_> = whole.rest.notes.iter().map(|note| note.text.as_str()).collect();
    assert!(notes.iter().any(|text| text.contains("device sent")), "a frame of the recorder: {notes:?}");
}

#[test]
fn samples_break_at_a_gap_which_the_metadata_tells() {
    let file = export!(clip());
    for text in [
        "scopewright.clock",
        "start of the export",
        "scopewright.gaps",
        "0001.from",
        "2000000 ns",
        "7000000 ns",
    ] {
        assert!(has(&file, text), "{text}");
    }
    let whole = read(&file).expect("it reads");
    let volts = |values: [(i64, &str); 3]| values.map(|(at, text)| (at, text.to_owned())).to_vec();
    assert_eq!(quantities(&whole, "Clip.Left"), volts([(0, "1 V"), (1_000_000, "3 V"), (7_000_000, "5 V")]));
    assert_eq!(quantities(&whole, "Clip.Right side"), volts([(0, "2 V"), (1_000_000, "4 V"), (7_000_000, "6 V")]));
    let notes: Vec<_> = whole.rest.notes.iter().map(|note| note.text.as_str()).collect();
    assert!(notes.iter().any(|text| text.contains("not drawn")), "the message of the gap: {notes:?}");
}

#[test]
fn levels_are_named_and_the_unknown_is_told_apart() {
    let whole = read(&export!(pins())).expect("it reads");
    assert_eq!(labels(&whole), ["IRQ.level", "SCL.level", "SDA [1].level"]);
    let names: Vec<_> = states(&whole, "SCL.level").into_iter().map(|(_, name)| name).collect();
    assert_eq!(names, ["HIGH", "LOW", "NOT_RECORDED", "HIGH"]);
}
