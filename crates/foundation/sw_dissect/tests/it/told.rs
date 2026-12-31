//! What a listener hears of a frame, as text, and frames made of bytes.

use sw_dissect::{Dissector, Field, Input, Place, Segment, Sink, Value, dissect};
use sw_items::net::{FrameNumber, LinkType, StreamNumber, TroubleKind};
use ww_si::{Bytes, Index};

/// Writes down everything it hears, a line each.
#[derive(Default)]
pub struct Told {
    pub lines: Vec<String>,
    /// The tracks items went to.
    pub tracks: Vec<&'static str>,
    depth: usize,
}

impl Sink for Told {
    fn enter(&mut self, dissector: &'static Dissector, at: usize) {
        self.lines.push(format!("{} @{at}", dissector.title));
        self.depth += 1;
    }

    fn leave(&mut self, _: usize) {
        assert_eq!(self.depth, 1, "a group left open");
        self.depth = 0;
    }

    fn field(&mut self, field: &'static Field, place: Place, value: Value<'_>) {
        assert!(sw_dissect::fields().any(|known| known == field), "{} is not declared", field.name);
        let line = format!("{}{} {}", "  ".repeat(self.depth), field.name, value.text(field.kind));
        self.lines.push(format!("{} @{}+{}", line.trim_end(), place.start, place.len()));
    }

    fn begin_group(&mut self) {
        self.depth += 1;
    }

    fn end_group(&mut self) {
        self.depth -= 1;
    }

    fn takes_items(&self) -> bool {
        true
    }

    fn item(&mut self, track: &'static str, item: &[u8]) {
        assert!(sw_dissect::TRACKS.iter().any(|port| port.name == track), "no track {track}");
        assert!(!item.is_empty(), "an empty item");
        self.tracks.push(track);
    }

    fn segment(&mut self, segment: &Segment) -> Option<StreamNumber> {
        self.lines
            .push(format!("  {} {} > {}: {} bytes", segment.protocol, segment.from, segment.to, segment.length.get()));
        Some(Index::new(0))
    }

    fn trouble(&mut self, layer: &'static str, kind: TroubleKind, at: usize) {
        self.lines.push(format!("! {layer} @{at}: {kind}"));
    }

    fn data(&mut self, place: Place, bytes: &[u8]) {
        assert_eq!(place.len(), bytes.len(), "the data at its place");
        self.lines.push(format!("data @{}+{}", place.start, place.len()));
    }
}

/// The Ethernet frame `data` as captured, of `length` bytes on the wire.
pub fn told((link, data, length): (LinkType, &[u8], usize)) -> Told {
    let mut told = Told::default();
    let number = FrameNumber::try_new(1).expect("from 1");
    dissect(Input { number, link, length: Bytes::new(length as u32), data }, &mut told);
    told
}

/// The bytes that `hex` writes, whatever spaces and lines lie between them.
pub fn bytes(hex: &str) -> Vec<u8> {
    let digits: Vec<u8> = hex.chars().filter_map(|digit| digit.to_digit(16)).map(|digit| digit as u8).collect();
    digits.as_chunks::<2>().0.iter().map(|[high, low]| high << 4 | low).collect()
}
