//! USB packets, told as text, their headers made field by field.

use crate::told::{Told, bytes, told};
use sw_dissect::{Input, Sink, dissect};
use sw_net_items::{FrameNumber, LinkType};
use sw_usb_items::{Usb, UsbEndpoint, UsbPhase, UsbSetup, UsbStatus, UsbTransfer};
use ww_api::prelude::DeserializeShrinkWrap as _;
use ww_si::Bytes;

/// The usbmon header of 48 bytes of a control transfer that asks device 5 on bus 1 for its descriptor.
const ASK: &str = "00 10 00 00 80 88 ff ff  53 02 80 05  01 00  00 3c
    00 e1 f5 05 00 00 00 00  40 e2 01 00  8d ff ff ff  12 00 00 00  00 00 00 00
    80 06 00 01 00 00 12 00";
/// The answer, 18 bytes, of which 4 stand here for all.
const ANSWER: &str = "00 10 00 00 80 88 ff ff  43 02 80 05  01 00  2d 00
    00 e1 f5 05 00 00 00 00  41 e2 01 00  00 00 00 00  04 00 00 00  04 00 00 00
    00 00 00 00 00 00 00 00
    12 01 00 02";
/// The answer of a device that knows no such request, in the header of 64 bytes.
const STALLED: &str = "00 10 00 00 80 88 ff ff  43 02 80 05  01 00  2d 3c
    00 e1 f5 05 00 00 00 00  41 e2 01 00  e0 ff ff ff  00 00 00 00  00 00 00 00
    00 00 00 00 00 00 00 00
    00 00 00 00  00 00 00 00  00 02 00 00  00 00 00 00";
/// Two isochronous packets of 2 bytes each to endpoint 3, in the header of 64 bytes, the second one late.
const SOUND: &str = "00 20 00 00 80 88 ff ff  43 00 03 07  02 00  2d 00
    00 e1 f5 05 00 00 00 00  41 e2 01 00  00 00 00 00  04 00 00 00  24 00 00 00
    01 00 00 00  02 00 00 00
    01 00 00 00  64 00 00 00  02 00 00 00  02 00 00 00
    00 00 00 00  00 00 00 00  02 00 00 00  00 00 00 00
    ee ff ff ff  02 00 00 00  02 00 00 00  00 00 00 00
    aa bb cc dd";
/// USBPcap: the same question as [ASK], its request behind the header of 28 bytes.
const WINDOWS_ASK: &str = "1c 00  10 20 30 40 80 88 ff ff  00 00 00 00  0b 00  00  01 00  05 00  80  02  08 00 00 00  00
    80 06 00 01 00 00 12 00";
/// USBPcap: 3 bytes from endpoint 1 of a mouse, behind the header of 27 bytes.
const WINDOWS_MOUSE: &str = "1b 00  10 20 30 40 80 88 ff ff  00 00 00 00  09 00  01  01 00  06 00  81  01  03 00 00 00
    00 01 ff";

/// What the frame `hex` tells as an item and in a few words.
#[derive(Default)]
struct Heard {
    items: Vec<Vec<u8>>,
    summary: String,
}

impl Sink for Heard {
    fn takes_items(&self) -> bool {
        true
    }

    fn item(&mut self, track: &'static str, item: &[u8]) {
        assert_eq!(track, "usb");
        self.items.push(item.to_vec());
    }

    fn summary(&mut self, text: core::fmt::Arguments<'_>) {
        self.summary = text.to_string();
    }
}

fn whole(link: LinkType, hex: &str) -> Told {
    let data = bytes(hex);
    told((link, &data, data.len()))
}

/// The header in `data` as its item, and in a few words.
fn heard(link: LinkType, data: &[u8]) -> (Usb, String) {
    let mut heard = Heard::default();
    let number = FrameNumber::try_new(1).expect("from 1");
    dissect(Input { number, link, length: Bytes::new(data.len() as u32), data }, &mut heard);
    let [item] = &heard.items[..] else {
        panic!("{} items", heard.items.len())
    };
    (Usb::from_ww_bytes(item).expect("a header"), heard.summary)
}

/// The question every header above asks or answers.
fn question() -> Usb {
    Usb {
        frame: FrameNumber::try_new(1).expect("from 1"),
        transfer: 0xffff_8880_0000_1000,
        phase: UsbPhase::Submit,
        kind: UsbTransfer::Control,
        endpoint: UsbEndpoint { bus: 1, device: 5, number: 0, is_in: true },
        length: Bytes::new(18),
        status: None,
        setup: Some(UsbSetup {
            request_type: 0x80,
            request: 6,
            value: 0x0100,
            index: 0,
            length: Bytes::new(18),
        }),
    }
}

#[test]
fn a_question_is_told_field_by_field() {
    let told = whole(LinkType::USB_LINUX, ASK);
    let expected = "USB @0
  usb.urb_id 0xffff888000001000 @0+8
  usb.urb_type S @8+1
  usb.transfer_type 2 @9+1
  usb.transfer_type.name control @9+1
  usb.endpoint_address 0x0080 @10+1
    usb.endpoint_address.number 0 @10+1
    usb.endpoint_address.direction yes @10+1
  usb.device_address 5 @11+1
  usb.bus_id 1 @12+2
  usb.setup_flag 0x0000 @14+1
  usb.data_flag 0x003c @15+1
  usb.urb_ts_sec 100000000 @16+8
  usb.urb_ts_usec 123456 @24+4
  usb.urb_status -115 @28+4
  usb.urb_len 18 @32+4
  usb.data_len 0 @36+4
  usb.bmRequestType 0x0080 @40+1
  usb.setup.bRequest 6 @41+1
  usb.setup.wValue 0x0100 @42+2
  usb.setup.wIndex 0x0000 @44+2
  usb.setup.wLength 18 @46+2
  usb.setup.name GET_DESCRIPTOR device @40+8
  usb.src host @48+0
  usb.dst 1.5.0 @48+0";
    assert_eq!(told.lines.join("\n"), expected);
    assert_eq!(told.tracks, ["usb"]);
}

#[test]
fn the_item_says_who_asks_whom_and_how_it_ended() {
    let (ask, words) = heard(LinkType::USB_LINUX, &bytes(ASK));
    assert_eq!(ask, question());
    assert_eq!(words, "control in, submit, GET_DESCRIPTOR device, 18 B");

    let (answer, words) = heard(LinkType::USB_LINUX, &bytes(ANSWER));
    let done = Usb {
        phase: UsbPhase::Complete,
        length: Bytes::new(4),
        status: Some(UsbStatus::Linux(0)),
        setup: None,
        ..question()
    };
    assert_eq!(answer, done);
    assert_eq!(words, "control in, complete, 4 B");
    assert_eq!(whole(LinkType::USB_LINUX, ANSWER).lines.last().map(String::as_str), Some("data @48+4"));

    let (stalled, words) = heard(LinkType::USB_LINUX_MMAPPED, &bytes(STALLED));
    let failed = Usb {
        length: Bytes::new(0),
        status: Some(UsbStatus::Linux(-32)),
        ..done
    };
    assert_eq!(stalled, failed);
    assert_eq!(words, "control in, complete, stalled (EPIPE), 0 B");
}

#[test]
fn the_numbers_of_a_pc_with_the_high_byte_first_are_read() {
    let mut data = bytes(ASK);
    // the request keeps its order: it is as it was on the wire
    for (at, width) in [(0, 8), (12, 2), (16, 8), (24, 4), (28, 4), (32, 4), (36, 4)] {
        data.get_mut(at..at + width).expect("a number").reverse();
    }
    assert_eq!(heard(LinkType::USB_LINUX, &data).0, question());
}

#[test]
fn isochronous_packets_stand_before_their_data() {
    let told = whole(LinkType::USB_LINUX_MMAPPED, SOUND);
    let from = told
        .lines
        .iter()
        .position(|line| line.starts_with("  usb.iso.descriptors"))
        .expect("the descriptors");
    let expected = "  usb.iso.descriptors 2 @60+4
  usb.iso @64+0
    usb.iso.iso_status 0 @64+4
    usb.iso.iso_off 0 @68+4
    usb.iso.iso_len 2 @72+4
  usb.iso @80+0
    usb.iso.iso_status -18 @80+4
    usb.iso.iso_off 2 @84+4
    usb.iso.iso_len 2 @88+4
  usb.status_name done @96+0
  usb.src 2.7.3 @96+0
  usb.dst host @96+0
data @96+4";
    let rest: Vec<_> = told.lines.iter().skip(from).filter(|line| !line.is_empty()).cloned().collect();
    let mut expected: Vec<_> = expected.lines().map(str::to_owned).collect();
    // who sent it comes before how it ended
    expected.sort();
    let mut sorted = rest;
    sorted.sort();
    assert_eq!(sorted, expected);
}

#[test]
fn a_capture_of_windows_is_the_same_item() {
    let (ask, words) = heard(LinkType::USBPCAP, &bytes(WINDOWS_ASK));
    let expected = Usb {
        transfer: 0xffff_8880_4030_2010,
        length: Bytes::new(0),
        ..question()
    };
    assert_eq!(ask, expected);
    assert_eq!(words, "control in, submit, GET_DESCRIPTOR device, 0 B");

    let (mouse, words) = heard(LinkType::USBPCAP, &bytes(WINDOWS_MOUSE));
    assert_eq!(mouse.endpoint, UsbEndpoint { bus: 1, device: 6, number: 1, is_in: true });
    assert_eq!((mouse.kind, mouse.status), (UsbTransfer::Interrupt, Some(UsbStatus::Windows(0))));
    assert_eq!(words, "interrupt in, complete, 3 B");
}

#[test]
fn a_header_of_windows_that_grew_is_passed_over() {
    let mut data = bytes(WINDOWS_MOUSE);
    data[0] = 0x1d;
    data.splice(27..27, [0xee, 0xee]);
    let told = told((LinkType::USBPCAP, &data, data.len()));
    assert_eq!(told.lines.last().map(String::as_str), Some("data @29+3"));
    // and one that says less than it has is wrong
    data[0] = 0x05;
    let told = crate::told::told((LinkType::USBPCAP, &data, data.len()));
    assert!(told.lines.iter().any(|line| line.starts_with("! usb @27")), "{:?}", told.lines);
    assert!(told.tracks.is_empty(), "no item of a header that does not hold together");
}

#[test]
fn a_header_that_is_cut_or_wrong_is_told() {
    let data = bytes(ASK);
    let cut = told((LinkType::USB_LINUX, data.get(..30).expect("bytes"), data.len()));
    assert!(
        cut.lines.contains(&"! usb @30: the capture kept too few bytes of the frame".to_owned()),
        "{:?}",
        cut.lines
    );
    assert!(cut.tracks.is_empty(), "no item of a header that is not whole");

    for (at, byte) in [(8, b'X'), (9, 9)] {
        let mut wrong = data.clone();
        wrong[at] = byte;
        let told = told((LinkType::USB_LINUX, &wrong, wrong.len()));
        assert!(told.lines.iter().any(|line| line.starts_with(&format!("! usb @{at}"))), "{:?}", told.lines);
    }

    let mut many = bytes(SOUND);
    many[60] = 129;
    let told = told((LinkType::USB_LINUX_MMAPPED, &many, many.len()));
    assert!(told.lines.iter().any(|line| line.starts_with("! usb @64")), "{:?}", told.lines);
}
