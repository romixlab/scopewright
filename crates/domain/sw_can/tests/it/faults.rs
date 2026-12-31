//! Errors on a bus as the logs of Linux tell them, in the text of candump and in a captured packet.

use sw_can::log::{BusFault, Candump, Event, LineFault, LogLines as _, UNSPECIFIC, captured};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_can_bus::{BusError, CanId, Direction, ErrorState, FrameKind, Phase, ProtocolError, Status};

/// The fault that the error frame with these `classes` and `data` tells, the same from both logs.
fn fault(classes: u32, data: [u8; 8]) -> BusFault {
    let id = 0x2000_0000 | classes;
    let digits: String = data.iter().map(|byte| format!("{byte:02X}")).collect();
    let line = Candump.line(format!("(1.5) can0 {id:08X}#{digits}").as_bytes());
    let Event::Fault(told) = line.expect("it reads").expect("it tells something").event else {
        panic!("an error frame is a fault of the bus");
    };
    let packet = [&id.to_be_bytes()[..], &[8, 0, 0, 0], &data].concat();
    assert_eq!(captured(&packet), Ok(Event::Fault(told)));
    told
}

fn error(kind: ProtocolError, dir: Direction) -> Option<BusError> {
    Some(BusError { kind, phase: Phase::Arbitration, dir })
}

#[test]
fn an_error_of_the_protocol_has_its_kind_and_direction() {
    use Direction::{Rx, Tx};
    let table = [
        (0x08, [0, 0, 0x04, 0, 0, 0, 0, 0], ProtocolError::Stuff, Rx),
        (0x08, [0, 0, 0x82, 0, 0, 0, 0, 0], ProtocolError::Form, Tx),
        (0x08, [0, 0, 0x08, 0, 0, 0, 0, 0], ProtocolError::Bit0, Rx),
        (0x08, [0, 0, 0x90, 0, 0, 0, 0, 0], ProtocolError::Bit1, Tx),
        (0x88, [0, 0, 0, 0x08, 0, 0, 0, 0], ProtocolError::Crc, Rx),
        (0x88, [0, 0, 0x80, 0x19, 0, 0, 0, 0], ProtocolError::Ack, Tx),
        (0x20, [0; 8], ProtocolError::Ack, Tx),
        // a transceiver's fault, and a frame that was not sent in time
        (0x10, [0; 8], UNSPECIFIC, Rx),
        (0x01, [0; 8], UNSPECIFIC, Tx),
    ];
    for (classes, data, kind, dir) in table {
        let told = fault(classes, data);
        assert_eq!(
            told,
            BusFault { error: error(kind, dir), status: None, is_overrun: false },
            "class {classes:#x} {data:x?}"
        );
    }
}

#[test]
fn a_state_of_the_controller_comes_with_its_counters() {
    let states = [
        (0x04, 0x04, ErrorState::Warning),
        (0x04, 0x20, ErrorState::Passive),
        (0x04, 0x40, ErrorState::Active),
        (0x40, 0, ErrorState::BusOff),
        (0x100, 0, ErrorState::Active),
    ];
    for (classes, controller, state) in states {
        let told = fault(classes, [0, controller, 0, 0, 0, 0, 0x60, 0x88]);
        let status = Status {
            state,
            tec: 0x60,
            rec: 0x88,
            last_error: None,
            last_data_error: None,
        };
        assert_eq!(told, BusFault { error: None, status: Some(status), is_overrun: false }, "class {classes:#x}");
    }
}

#[test]
fn a_frame_of_two_classes_tells_both_and_an_overflow_is_a_loss() {
    let both = fault(0x0C, [0, 0x10, 0x04, 0, 0, 0, 0, 0x88]);
    assert_eq!(both.error, error(ProtocolError::Stuff, Direction::Rx));
    assert_eq!(both.status.map(|status| status.state), Some(ErrorState::Passive));
    let overflow = fault(0x04, [0, 0x01, 0, 0, 0, 0, 0, 0]);
    assert_eq!(overflow, BusFault { error: None, status: None, is_overrun: true });
}

#[test]
fn an_error_without_a_kind_is_an_item_all_the_same() {
    let error = error(UNSPECIFIC, Direction::Rx).expect("an error");
    let bytes = error.to_ww_bytes_owned().expect("it encodes");
    assert_eq!(BusError::from_ww_bytes_owned(&bytes).expect("it reads"), error);
}

#[test]
fn a_captured_packet_is_a_frame_of_each_kind() {
    let kind = |head: [u8; 8], data: &[u8]| match captured(&[&head[..], data].concat()) {
        Ok(Event::Frame { frame, is_sent: false }) => Ok((frame.id, frame.kind, frame.data.len())),
        Ok(other) => panic!("a frame that is not said to be sent, not {other:?}"),
        Err(fault) => Err(fault),
    };
    let standard = CanId::standard(0x123).expect("11 bits");
    let extended = CanId::extended(0x18FF_01FE).expect("29 bits");
    assert_eq!(kind([0, 0, 1, 0x23, 2, 0, 0, 0], &[1, 2]), Ok((standard, FrameKind::Data, 2)));
    assert_eq!(kind([0x98, 0xFF, 0x01, 0xFE, 0, 0, 0, 0], &[]), Ok((extended, FrameKind::Data, 0)));
    let fd = FrameKind::Fd { brs: true, esi: false };
    assert_eq!(kind([0, 0, 1, 0x23, 12, 5, 0, 0], &[7; 12]), Ok((standard, fd, 12)));
    let remote = kind([0x40, 0, 1, 0x23, 4, 0, 0, 0], &[]);
    assert!(matches!(remote, Ok((_, FrameKind::Remote { len }, 0)) if len.value() == 4), "{remote:?}");
    let long = kind([0, 0, 1, 0x23, 8, 0, 0, 12], &[7; 8]);
    assert!(matches!(long, Ok((_, FrameKind::DataLongDlc { dlc }, 8)) if dlc.value() == 12), "{long:?}");
    assert_eq!(kind([0, 0, 1, 0x23, 4, 0, 0, 0], &[1, 2]), Err(LineFault::Data), "it is cut");
    assert_eq!(kind([0, 0, 1, 0x23, 9, 4, 0, 0], &[1; 9]), Err(LineFault::Data), "no frame has 9 bytes");
    assert_eq!(kind([0, 0, 0xF1, 0x23, 0, 0, 0, 0], &[]), Err(LineFault::Identifier));
    assert_eq!(captured(&[0, 0]), Err(LineFault::Identifier));
}
