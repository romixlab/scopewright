//! Any bytes as a frame, for the fuzz target `dissect`, the replay of its corpus and the other tests.
//!
//! The first two bytes are the link type, the third says how many bytes the capture cut; the rest is the frame.

use sw_dissect::{Dissector, Field, Input, LAYERS_MAX, Place, Segment, Sink, Value, ValueKind, dissect};
use sw_items::net::{FrameNumber, LinkType, StreamNumber, TroubleKind};
use ww_si::{Bytes, Index};

/// Checks each thing it hears against the frame.
struct Checks {
    len: usize,
    layers: usize,
    groups: usize,
    is_inside: bool,
}

impl Sink for Checks {
    fn enter(&mut self, _: &'static Dissector, at: usize) {
        assert!(!self.is_inside, "a layer within another");
        assert!(at <= self.len, "a layer past the frame");
        self.layers += 1;
        assert!(self.layers <= LAYERS_MAX, "too many layers");
        self.is_inside = true;
    }

    fn leave(&mut self, at: usize) {
        assert!(at <= self.len, "a layer past the frame");
        self.is_inside = false;
        self.groups = 0;
    }

    fn field(&mut self, field: &'static Field, place: Place, value: Value<'_>) {
        assert!(place.start <= place.end, "{} is backwards", field.name);
        assert!(place.end <= self.len, "{} is past the frame", field.name);
        assert!(value != Value::Group || field.kind == ValueKind::Group, "{} has no value", field.name);
    }

    fn begin_group(&mut self) {
        self.groups += 1;
    }

    fn end_group(&mut self) {
        assert!(self.groups > 0, "the end of no group");
        self.groups -= 1;
    }

    fn takes_items(&self) -> bool {
        true
    }

    fn item(&mut self, track: &'static str, item: &[u8]) {
        assert!(!item.is_empty(), "an empty item of {track}");
    }

    fn segment(&mut self, _: &Segment) -> Option<StreamNumber> {
        Some(Index::new(u32::MAX))
    }

    fn trouble(&mut self, layer: &'static str, _: TroubleKind, at: usize) {
        assert!(at <= self.len, "a trouble of {layer} past the frame");
    }

    fn data(&mut self, place: Place, bytes: &[u8]) {
        assert_eq!(place.len(), bytes.len(), "the data at its place");
    }
}

/// Dissects the frame `data` stands for; gives how many layers it has.
///
/// # Panics
///
/// When something is told outside the frame: what the fuzzer looks for.
pub fn check(data: &[u8]) -> usize {
    let [high, low, cut, frame @ ..] = data else {
        return 0;
    };
    let link = LinkType(u16::from_be_bytes([*high, *low]));
    let length = Bytes::new(frame.len() as u32 + u32::from(*cut));
    let number = FrameNumber::try_new(1).expect("from 1");
    let mut checks = Checks { len: frame.len(), layers: 0, groups: 0, is_inside: false };
    dissect(Input { number, link, length, data: frame }, &mut checks);
    checks.layers
}
