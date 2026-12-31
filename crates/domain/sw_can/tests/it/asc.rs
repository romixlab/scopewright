//! Vector's ASC, line by line, and what the app exports read back.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use crate::{frame, read};
use sw_can::log::{Asc, BusFault, Candump, Event, LineFault, LogLines as _, UNSPECIFIC};
use ww_can_bus::{BusError, CanId, Direction, FrameKind, Phase, ProtocolError};
use ww_si::Nanos;

/// An ASC file in base 16 whose times count from its start, up to the line of its first event.
const HEAD: &str = "date Wed Dec 30 10:00:00.000 2026\nbase hex  timestamps absolute\ninternal events logged\n";

/// A reader that read [HEAD].
fn begun() -> Asc {
    let mut asc = Asc::default();
    assert!(read(&mut asc, HEAD).is_empty(), "a head tells nothing of a bus");
    asc
}

/// The identifier, the kind and the data of the frame in `line`.
fn parts(line: &str) -> Result<Option<(CanId, FrameKind, Vec<u8>)>, LineFault> {
    let logged = begun().line(line.as_bytes())?;
    Ok(logged.map(|logged| {
        let (frame, _) = frame(logged);
        (frame.id, frame.kind, frame.data.to_vec())
    }))
}

fn standard(id: u16) -> CanId {
    CanId::standard(id).expect("11 bits")
}

#[test]
fn a_line_of_each_kind_is_a_frame() {
    let extended = CanId::extended(0x18FF_01FE).expect("29 bits");
    let table = [
        ("0.1 1  100 Rx   d 4 E0 2E 5A 00", (standard(0x100), FrameKind::Data, vec![0xE0, 0x2E, 0x5A, 0])),
        ("0.1 1  0 Rx   d 0", (standard(0), FrameKind::Data, vec![])),
        ("0.1 1  18FF01FEx Tx   d 2 01 02 Length = 1 BitCount = 2", (extended, FrameKind::Data, vec![1, 2])),
        (
            "0.1 CANFD   1 Rx        123                                  1 0 8 8 1 2 3 4 5 6 7 8",
            (standard(0x123), FrameKind::Fd { brs: true, esi: false }, (1..=8).collect()),
        ),
        (
            "0.1 CANFD   1 Tx        123  EngineData  0 1 9 12 1 2 3 4 5 6 7 8 9 a b c 0 0 5000 0 0 0 0 0",
            (standard(0x123), FrameKind::Fd { brs: false, esi: true }, (1..=12).collect()),
        ),
        // a line of CAN FD may hold a classic frame, as its flags say
        (
            "0.1 CANFD   1 Rx        123  0 0 2 2 AA BB 0 0 0 0 0 0 0 0",
            (standard(0x123), FrameKind::Data, vec![0xAA, 0xBB]),
        ),
    ];
    for (line, expected) in table {
        assert_eq!(parts(line), Ok(Some(expected)), "{line}");
    }
}

#[test]
fn a_remote_frame_has_a_length_or_none_and_a_long_code_is_8_bytes() {
    for (line, expected) in [("0.1 2 321 Rx r", 0), ("0.1 2 321 Rx r 4", 4), ("0.1 2 321 Rx r Length = 0", 0)] {
        let read = parts(line);
        assert!(
            matches!(&read, Ok(Some((_, FrameKind::Remote { len }, data))) if len.value() == expected && data.is_empty()),
            "{read:?}"
        );
    }
    let long = parts("0.1 1 100 Rx d f 1 2 3 4 5 6 7 8");
    assert!(
        matches!(&long, Ok(Some((_, FrameKind::DataLongDlc { dlc }, data))) if dlc.value() == 15 && data.len() == 8),
        "{long:?}"
    );
}

#[test]
fn a_line_with_a_mistake_says_which() {
    let long = format!("0.1 1 100 Rx d 1 AA{}", " ".repeat(2_000));
    let mistakes = [
        ("0,1 1 100 Rx d 1 AA", LineFault::Time),
        ("0.1 1 800 Rx d 1 AA", LineFault::Identifier),
        ("0.1 1 EngineData Rx d 1 AA", LineFault::Identifier),
        ("0.1 1 100 Rx d 3 AA BB", LineFault::Data),
        ("0.1 1 100 Rx d 1 AAA", LineFault::Data),
        ("0.1 1 100 Rx x", LineFault::Data),
        ("0.1 CANFD 1 Rx 123 1 0 9 9 1 2 3 4 5 6 7 8 9", LineFault::Data),
        (long.as_str(), LineFault::TooLong),
    ];
    for (line, fault) in mistakes {
        assert_eq!(parts(line), Err(fault), "{line:.40}");
    }
}

#[test]
fn comments_triggers_and_other_events_tell_nothing_of_a_bus() {
    let lines = [
        "",
        "// version 13.0.0",
        "Begin Triggerblock Wed Dec 30 10:00:00.000 2026",
        "   0.000000 Start of measurement",
        "   0.100000 1  Statistic: D 0 R 0 XD 0 XR 0 E 0 O 0 B 0.00%",
        "   0.100000 1  321 TxRq d 1 07",
        "End TriggerBlock",
    ];
    for line in lines {
        assert_eq!(begun().line(line.as_bytes()), Ok(None), "{line}");
    }
}

#[test]
fn an_error_frame_is_an_error_of_its_bus() {
    let error = |kind, dir| {
        let error = BusError { kind, phase: Phase::Arbitration, dir };
        Event::Fault(BusFault { error: Some(error), status: None, is_overrun: false })
    };
    let table = [
        ("0.1 2  ErrorFrame", error(UNSPECIFIC, Direction::Rx)),
        ("0.1 2  ErrorFrame ECC: 10100010", error(ProtocolError::Stuff, Direction::Rx)),
        ("0.1 2  ErrorFrame ECC: 01000010", error(ProtocolError::Form, Direction::Tx)),
        ("0.1 CANFD 2 Rx ErrorFrame", error(UNSPECIFIC, Direction::Rx)),
    ];
    for (line, expected) in table {
        let logged = begun().line(line.as_bytes()).expect("it reads").expect("it tells something");
        assert_eq!((logged.bus.as_str(), logged.event), ("2", expected), "{line}");
    }
}

#[test]
fn relative_times_add_up_over_lines_without_a_frame_and_with_a_mistake() {
    let log = include_str!("../../../../../fuzz/corpus/can_log/asc_relative");
    let mut asc = Asc::default();
    let logged = read(&mut asc, log);
    let millis: Vec<i64> = logged.iter().map(|logged| logged.at.get() / 1_000_000).collect();
    assert_eq!(millis, [500, 1_000, 1_100, 1_300, 1_400]);
    assert_eq!(asc.date(), Some("2026-12-30 15:04:05.250"));
    let (first, _) = frame(logged[0].clone());
    assert_eq!((first.id, first.data.to_vec()), (standard(256), vec![224, 46, 0]), "base 10 holds for both");

    for lost in ["0.5 1 100 Rx x".to_owned(), format!("0.5 1 100 Rx d 1 07{}", " ".repeat(2_000))] {
        assert!(asc.line(lost.as_bytes()).is_err());
    }
    let next = asc.line(b"0.1 1 100 Rx d 0").expect("it reads").expect("a frame");
    assert_eq!(next.at, Nanos::new(2_500_000_000));
}

#[test]
fn a_date_reads_in_either_half_of_the_day_and_in_german() {
    let dates: [(&[u8], Option<&str>); 6] = [
        (b"date Wed Dec 30 10:00:00.000 2026", Some("2026-12-30 10:00:00.000")),
        (b"date Fri Jan 2 12:05:06.5 am 2026", Some("2026-01-02 00:05:06.5")),
        (b"date Fri Jan 2 12:05:06 PM 2026", Some("2026-01-02 12:05:06")),
        (b"date Mon M\xe4r 2 09:00:00.000 2026", Some("2026-03-02 09:00:00.000")),
        (b"date Wed 30 Dec 2026", None),
        (b"date", None),
    ];
    for (line, expected) in dates {
        let mut asc = Asc::default();
        assert_eq!(asc.line(line), Ok(None));
        assert_eq!(asc.date(), expected, "{}", String::from_utf8_lossy(line));
    }
}

/// The two files are what the app's export writes of the same frames of two buses.
#[test]
fn what_the_app_exports_reads_back_the_same_from_either_log() {
    let mut asc = Asc::default();
    let from_asc = read(&mut asc, include_str!("../../../../../fuzz/corpus/can_log/export_asc"));
    let from_candump = read(&mut Candump, include_str!("../../../../../fuzz/corpus/can_log/export_candump"));
    assert_eq!(asc.date(), Some("2025-11-15 09:46:41.000"));
    assert_eq!((from_asc.len(), from_candump.len()), (6, 6));
    let begins = 1_763_200_001_000_000_000;
    for (left, right) in from_asc.into_iter().zip(from_candump) {
        assert_eq!(left.at.get() + begins, right.at.get());
        // candump has no room for a space in a name
        assert_eq!(left.bus.replace(' ', "_"), right.bus);
        assert_eq!(left.event, right.event);
    }
}
