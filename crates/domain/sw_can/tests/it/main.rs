//! CAN logs of other programs, line by line.

mod corpus;
mod fuzzed;

use sw_can::log::{Candump, LineFault, LogFormat, LogLines as _, format_of};
use ww_can_bus::{CanId, FrameKind};
use ww_si::Nanos;

#[test]
fn a_line_of_candump_is_a_frame_at_its_time() {
    let line = b"(1436509052.249713) vcan0 044#2A366C2BBA";
    let logged = Candump.line(line).expect("it reads").expect("it holds a frame");
    assert_eq!((logged.at, logged.bus.as_str()), (Nanos::new(1_436_509_052_249_713_000), "vcan0"));
    assert_eq!(logged.frame.id, CanId::standard(0x44).expect("11 bits"));
    assert_eq!(**logged.frame.data, [0x2A, 0x36, 0x6C, 0x2B, 0xBA]);
}

#[test]
fn candump_tells_every_kind_of_frame() {
    let kind = |word: &str| {
        Candump
            .line(format!("(0.5) can1 {word}").as_bytes())
            .map(|logged| logged.map(|logged| logged.frame.kind))
    };
    assert_eq!(kind("18FF01FE#"), Ok(Some(FrameKind::Data)));
    assert_eq!(kind("123##1AABB"), Ok(Some(FrameKind::Fd { brs: true, esi: false })));
    assert!(matches!(kind("123#R4"), Ok(Some(FrameKind::Remote { len })) if len.value() == 4));
    assert!(matches!(kind("123#1122334455667788_9"), Ok(Some(FrameKind::DataLongDlc { dlc })) if dlc.value() == 9));
    assert_eq!(kind("20000080#0000000000000000"), Err(LineFault::ErrorFrame));
}

#[test]
fn a_line_with_a_mistake_says_which() {
    let mistakes: [(&[u8], LineFault); 6] = [
        (b"12.5 can0 123#", LineFault::Time),
        (b"(12.5)", LineFault::Bus),
        (b"(12.5) can0 12345#", LineFault::Identifier),
        (b"(12.5) can0 FFF#", LineFault::Identifier),
        (b"(12.5) can0 123#ABC", LineFault::Data),
        (b"(12.5) can0 123#112233445566778899", LineFault::Data),
    ];
    for (line, fault) in mistakes {
        assert_eq!(Candump.line(line), Err(fault), "{:?}", str::from_utf8(line));
    }
    assert_eq!(Candump.line(b"  "), Ok(None));
    assert_eq!(Candump.line(&[b'1'; 2_000]), Err(LineFault::TooLong));
}

#[test]
fn a_log_is_known_by_its_first_lines() {
    assert_eq!(format_of(b"\n(0.1) can0 123#00\n"), Some(LogFormat::Candump));
    assert_eq!(
        format_of(b"date Wed Dec 30 10:00:00.000 2026\nbase hex  timestamps absolute\n"),
        Some(LogFormat::Asc)
    );
    assert_eq!(format_of(b"(a remark)"), None);
}
