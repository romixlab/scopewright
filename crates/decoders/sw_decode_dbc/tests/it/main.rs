//! The DBC decoder, fed as its host feeds it.

mod lanes;

use sw_decode_api::{BadFile, DecodeFile, Decoded, Decoder, DecoderKind, Input, NotAnItem, Span};
use sw_decode_dbc::{DBC, FRAMES, MESSAGES};
use sw_items::can::{CanMessageOwned, CanProblem, RawNumber};
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, MaxLen, RefVec, SerializeShrinkWrap as _};
use ww_can_bus::{CanId, Frame, FrameKind, RxFrame};
use ww_si::{Bytes, Nanos};

/// A file with an engine at 0x100, and at 0x18FF01FE a gear with pages.
const FILE: &[u8] = include_bytes!("../../../../../fuzz/corpus/dbc/engine");

/// The kind of [FILE] with `lanes`.
fn kind(lanes: &[&str]) -> DecoderKind {
    (DBC.make)(&DecodeFile { name: "engine.dbc", bytes: FILE, lanes }).expect("a good file")
}

/// Feeds `decoder` a frame of `id` with `data` at `at`.
fn feed(decoder: &mut dyn Decoder, (id, data): (u32, &[u8]), at: i64, written: &mut Vec<Decoded>) {
    let id = u16::try_from(id).ok().and_then(CanId::standard).or(CanId::extended(id)).expect("an identifier");
    let frame = Frame {
        id,
        kind: FrameKind::Data,
        data: MaxLen::new_unchecked(RefVec::new_bytes(data)),
    };
    let mut buffer = [0; 128];
    let item = RxFrame { frame, filter: None }.to_ww_bytes(&mut buffer).expect("a frame");
    let span = Span { start: Nanos::new(at), end: Nanos::new(at + 10) };
    decoder.feed(Input { port: &FRAMES.name, span, item }, written).expect("a frame");
}

/// The messages among `written`.
fn messages(written: &[Decoded]) -> Vec<CanMessageOwned> {
    let of_messages = written.iter().filter(|decoded| decoded.port == MESSAGES.name);
    of_messages
        .map(|decoded| CanMessageOwned::from_ww_bytes_owned(&decoded.item).expect("a message"))
        .collect()
}

#[test]
fn a_frame_of_the_file_becomes_a_message_with_its_signals() {
    let mut decoder = kind(&[]).make(&[]).expect("no parameters");
    let mut written = Vec::new();
    feed(&mut *decoder, (0x100, &[0x10, 0x27, 0x82, 0xFF, 0x38, 0, 1, 0]), 0, &mut written);
    feed(&mut *decoder, (0x200, &[1]), 100, &mut written);
    let messages = messages(&written);
    assert_eq!(messages.len(), 1, "a frame the file does not know is left alone");
    let engine = &messages[0];
    let told: Vec<_> = engine
        .signals
        .iter()
        .map(|signal| (signal.name.as_str(), signal.raw, signal.value, signal.unit.as_str()))
        .collect();
    assert_eq!(
        told,
        [
            ("Speed", RawNumber::Unsigned(10_000), 2_500.0, "rpm"),
            ("Coolant", RawNumber::Unsigned(130), 90.0, "degC"),
            ("Torque", RawNumber::Signed(-200), -100.0, "Nm"),
            ("State", RawNumber::Unsigned(1), 1.0, ""),
        ]
    );
    assert_eq!(engine.signals[3].label.as_ref().map(|label| label.as_str()), Some("Cranking"));
    assert_eq!((engine.name.as_str(), engine.problem.clone()), ("Engine", None));
}

#[test]
fn a_short_frame_gives_the_signals_it_holds_and_says_so() {
    let mut decoder = kind(&[]).make(&[]).expect("no parameters");
    let mut written = Vec::new();
    feed(&mut *decoder, (0x100, &[0, 0, 40]), 0, &mut written);
    let messages = messages(&written);
    assert_eq!(messages[0].signals.len(), 2);
    let problem = messages[0].problem.clone();
    assert_eq!(problem, Some(CanProblem::Short { wanted: Bytes::new(8), got: Bytes::new(3) }));
}

#[test]
fn an_extended_frame_has_the_signals_of_its_page() {
    let mut decoder = kind(&[]).make(&[]).expect("no parameters");
    let mut written = Vec::new();
    feed(&mut *decoder, (0x18FF_01FE, &[1, 0x9C, 0xFF, 0]), 0, &mut written);
    let messages = messages(&written);
    let names: Vec<_> = messages[0].signals.iter().map(|signal| signal.name.as_str()).collect();
    assert_eq!(names, ["Page", "Oil"]);
    assert_eq!(messages[0].signals[1].value, -10.0);
}

#[test]
fn bytes_that_are_no_frame_are_refused() {
    let mut decoder = kind(&[]).make(&[]).expect("no parameters");
    let mut written: Vec<Decoded> = Vec::new();
    let input = Input { port: &FRAMES.name, span: Span::at(Nanos::new(0)), item: &[] };
    assert_eq!(decoder.feed(input, &mut written), Err(NotAnItem));
}

#[test]
fn a_file_without_messages_or_the_lane_asked_for_is_refused() {
    let made = |bytes: &[u8], lanes: &[&str]| (DBC.make)(&DecodeFile { name: "x.dbc", bytes, lanes }).err();
    assert_eq!(made(b"hello", &[]), Some(BadFile::Nothing));
    assert_eq!(made(FILE, &["Engine.Sped"]), Some(BadFile::NoLane("Engine.Sped".to_owned())));
}
