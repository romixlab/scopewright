//! The items of a run judged, a piece at a time.

use crate::fields::{Of, Rule};
use crate::open::Seen;
use crate::results::{Numbers, Piece};
use std::ops::Range;
use sw_api_types::TrackRef;
use sw_can_items::RawNumber;
use sw_capture::eventfull_store::{Store, StoreError};
use sw_dbc::Database;
use sw_filter::{Filter, Found, Value};
use sw_net::{Streams, Walk};
use sw_net_items::Frame;
use sw_reader::{FieldCell, ItemColumns, NumberedItem};
use sw_track_reads::Opened;
use ww_api::prelude::DeserializeShrinkWrap as _;
use ww_can_bus::{FrameKind, RxFrame};

/// What the items `ordinals` of `opened` are by `rule`, with their fields read as `of` says, and what they were where `numbers`
/// are open. Nothing is held between two
/// pieces, so a piece is as long as a stop may wait.
///
/// # Errors
///
/// Why they do not read, in words.
pub(crate) fn piece(
    (store, track, opened): (&Store, TrackRef, &Opened<'_>),
    (of, rule): (&Of, &Rule),
    (ordinals, numbers): (Range<u64>, Numbers),
) -> Result<Piece, String> {
    let ordinals = (ordinals, numbers == Numbers::Open);
    match rule {
        Rule::Packets(filter) => packets((store, track, opened), filter, ordinals),
        Rule::Items(filter) => items(opened, (of, filter), ordinals),
    }
}

/// How one item was judged; `None` where it does not read, or the filter cannot be worked out with what it holds.
type Judged = Option<bool>;

impl Piece {
    fn note(&mut self, ordinal: u64, judged: Judged) {
        match judged {
            Some(true) => self.matches.push(ordinal),
            Some(false) => {}
            None => self.unread.push(ordinal),
        }
    }
}

fn items(opened: &Opened<'_>, (of, filter): (&Of, &Filter), (ordinals, is_open): (Range<u64>, bool)) -> Result<Piece, String> {
    let mut piece = Piece::default();
    let mut found = filter.found();
    for item in opened.reader.numbered(ordinals) {
        let item = item.map_err(|error| error.to_string())?;
        found.clear();
        if is_open {
            piece.seen.push((item.ordinal, Seen::of(&item)));
        }
        let is_read = match of {
            Of::Can(database) => tell_frame(&mut found, &item.payload, database.as_deref()),
            Of::Columns(columns) => tell_columns(&mut found, opened, columns, &item),
            Of::Told | Of::Packets | Of::Numbers => tell_told(&mut found, opened, &item),
        };
        piece.note(item.ordinal, if is_read { filter.judge(&found) } else { None });
    }
    Ok(piece)
}

/// The packets judged in their order from the first of `ordinals`, beside the headers that number their connections.
fn packets(
    (store, track, opened): (&Store, TrackRef, &Opened<'_>),
    filter: &sw_net::Filter,
    (ordinals, is_open): (Range<u64>, bool),
) -> Result<Piece, String> {
    let mut reads = opened.reader.numbered(ordinals).peekable();
    let from = match reads.peek() {
        Some(Ok(first)) => first.start,
        Some(Err(error)) => return Err(error.to_string()),
        None => return Ok(Piece::default()),
    };
    let streams = filter
        .asks_streams()
        .then(|| Streams::of(store, track))
        .transpose()
        .map_err(|error| error.to_string())?;
    let headers = streams.as_ref().map(Streams::headers).transpose().map_err(|error| error.to_string())?;
    let walk = headers.as_ref().map(|headers| headers.walk(from));
    let walk = walk.transpose().map_err(|error| error.to_string())?;
    walked(reads, filter, (walk, is_open))
}

/// The packets `reads` judged one after the other, `walk` going along; with what they were where they are open.
fn walked(
    reads: impl Iterator<Item = Result<NumberedItem, StoreError>>,
    filter: &sw_net::Filter,
    (mut walk, is_open): (Option<Walk<'_>>, bool),
) -> Result<Piece, String> {
    let mut piece = Piece::default();
    for item in reads {
        let item = item.map_err(|error| error.to_string())?;
        if is_open {
            piece.seen.push((item.ordinal, Seen::of(&item)));
        }
        let judged = match Frame::from_ww_bytes(&item.payload) {
            Ok(frame) => sw_net::judge(filter, (item.start, &frame), walk.as_mut()).map_err(|error| error.to_string())?,
            Err(_) => None,
        };
        piece.note(item.ordinal, judged);
    }
    Ok(piece)
}

/// Tells `found` the fields of the received frame `payload`; `false` where it is none.
fn tell_frame(found: &mut Found<'_>, payload: &[u8], database: Option<&Database>) -> bool {
    let Ok(received) = RxFrame::from_ww_bytes(payload) else {
        return false;
    };
    let frame = &received.frame;
    let data = frame.data.as_slice();
    let (length, is_remote) = match frame.kind {
        FrameKind::Remote { len } => (i128::from(len.value()), true),
        _ => (i128::try_from(data.len()).unwrap_or(i128::MAX), false),
    };
    found.named("id", &Value::Whole(frame.id.raw().into()));
    found.named("extended", &Value::Flag(frame.id.is_extended()));
    found.named("length", &Value::Whole(length));
    if !data.is_empty() {
        found.named("data", &Value::Bytes(data));
    }
    found.named("kind", &Value::Text(sw_can::kind_text(frame.kind)));
    let Some(message) = database.and_then(|database| database.messages.get(&frame.id)) else {
        return true;
    };
    found.named("name", &Value::Text(&message.name));
    // a remote frame asks for the message and carries none of it
    if is_remote {
        return true;
    }
    for signal in message.picked(data) {
        let Some(raw) = signal.raw(data) else { continue };
        let is_called = |name: &str| match name.strip_suffix(signal.name.as_str()) {
            Some("") => true,
            Some(before) => before.strip_suffix('.') == Some(message.name.as_str()),
            None => false,
        };
        found.field(is_called, &signal_value(signal, raw));
        if let Some(label) = signal.label(raw) {
            found.field(is_called, &Value::Text(label));
        }
    }
    true
}

/// The value of `signal` with the number `raw`: whole where the file neither scales nor moves it, so that it is exact.
fn signal_value(signal: &sw_dbc::Signal, raw: RawNumber) -> Value<'static> {
    // a file writes a factor of 1 and an offset of 0 as such
    let is_plain = signal.factor.to_bits() == 1.0_f64.to_bits() && signal.offset.abs().to_bits() == 0;
    match raw {
        RawNumber::Unsigned(number) if is_plain => Value::Whole(number.into()),
        RawNumber::Signed(number) if is_plain => Value::Whole(number.into()),
        _ => Value::Real(signal.value(raw)),
    }
}

fn tell_columns(found: &mut Found<'_>, opened: &Opened<'_>, columns: &ItemColumns, item: &NumberedItem) -> bool {
    let value = opened.decoder.decode_numbered(item);
    if !value.is_decoded() {
        return false;
    }
    for (column, cell) in columns.columns().iter().zip(columns.cells(&value)) {
        tell_cell(found, &column.name, &cell);
    }
    true
}

fn tell_told(found: &mut Found<'_>, opened: &Opened<'_>, item: &NumberedItem) -> bool {
    let value = opened.decoder.decode_numbered(item);
    if !value.is_decoded() {
        return false;
    }
    for (name, cell) in value.told_cells() {
        tell_cell(found, name, &cell);
    }
    true
}

fn tell_cell(found: &mut Found<'_>, name: &str, cell: &FieldCell) {
    let value = match cell {
        FieldCell::Empty => return,
        FieldCell::Bool(flag) => Value::Flag(*flag),
        FieldCell::Int(number) => Value::Whole(*number),
        FieldCell::F32(number) => Value::Real((*number).into()),
        FieldCell::F64(number) => Value::Real(*number),
        FieldCell::Text(text) => Value::Text(text),
        FieldCell::Bytes(bytes) => Value::Bytes(bytes),
    };
    found.named(name, &value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Fields;
    use std::sync::Arc;
    use sw_filter::{Asks, Builder, Compare, Evaluate, Held, Literal, Span, Test};
    use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
    use ww_can_bus::{CanId, FrameOwned, RxFrameOwned};

    /// An engine with a speed of a quarter of the raw number, and a gear with names.
    const ENGINE: &str = r#"
BO_ 291 Engine: 4 ECU
 SG_ EngineSpeed : 0|16@1+ (0.25,0) [0|16000] "rpm" ECU
 SG_ Gear : 16|8@1+ (1,0) [0|8] "" ECU
BO_ 512 Motor: 2 ECU
 SG_ EngineSpeed : 0|16@1+ (1,0) [0|16000] "rpm" ECU
VAL_ 291 Gear 0 "Park" 1 "Drive" ;
"#;

    fn frame(id: u16, data: &[u8]) -> Vec<u8> {
        let frame = FrameOwned {
            id: CanId::standard(id).expect("an identifier of 11 bits"),
            data: MaxLen::new(data.to_vec()).expect("a frame's data"),
            kind: FrameKind::Data,
        };
        RxFrameOwned { frame, filter: None }.to_ww_bytes_owned().expect("the frame encodes")
    }

    /// The leaf `EngineSpeed * 2 > 6000`, which no check answers.
    struct TwiceOver6000;

    impl Evaluate for TwiceOver6000 {
        fn passes(&self, values: &[&Held]) -> Option<bool> {
            match values {
                [Held::Real(speed)] => Some(speed * 2.0 > 6000.0),
                _ => None,
            }
        }
    }

    /// The test of the field `name`, one that the frames of [ENGINE] offer.
    fn field(built: &mut Builder, name: &str, asks: Asks) -> Test {
        let fields = Fields::can(Some(Arc::new(sw_dbc::parse(ENGINE.as_bytes()))));
        let offered = fields.offered().iter().find(|offered| offered.name == name);
        built.check(name, offered.expect("the frames offer it").named, asks)
    }

    /// Whether the frame passes the filter of the test that `test` makes.
    fn passes(payload: &[u8], test: impl FnOnce(&mut Builder) -> Test) -> bool {
        let database = sw_dbc::parse(ENGINE.as_bytes());
        let mut built = Builder::default();
        let test = test(&mut built);
        let filter = built.build(test);
        let mut found = filter.found();
        assert!(tell_frame(&mut found, payload, Some(&database)), "the frame reads");
        filter.holds(&found)
    }

    fn is(compare: Compare, number: i128) -> Asks {
        Asks::Is(compare, Literal::Whole(number))
    }

    fn is_text(compare: Compare, text: &str) -> Asks {
        Asks::Is(compare, Literal::Bytes(text.as_bytes().to_vec()))
    }

    #[test]
    fn a_frame_is_judged_by_its_identifier_and_its_signals() {
        // 0x3000 / 4 is 3072 rpm, in Drive
        let engine = frame(0x123, &[0x00, 0x30, 0x01, 0x00]);
        let range = Span::Range(Literal::Whole(0x100), Literal::Whole(0x1FF));
        for (name, asks) in [
            ("id", is(Compare::Equal, 0x123)),
            ("id", Asks::In(vec![range])),
            ("length", is(Compare::Equal, 4)),
            ("EngineSpeed", is(Compare::Greater, 3000)),
            ("Engine.EngineSpeed", is(Compare::Equal, 3072)),
            ("name", is_text(Compare::Equal, "Engine")),
            ("Gear", is_text(Compare::Equal, "Drive")),
            ("Gear", is(Compare::Equal, 1)),
            ("Gear", is_text(Compare::Unequal, "Park")),
        ] {
            assert!(passes(&engine, |built| field(built, name, asks.clone())), "{name} {asks:?}");
        }
        for (name, asks) in [
            ("EngineSpeed", is(Compare::Greater, 3072)),
            ("Motor.EngineSpeed", is(Compare::Greater, 0)),
            ("Gear", is(Compare::Unequal, 1)),
            ("Gear", is_text(Compare::Unequal, "Drive")),
            ("id", is(Compare::Equal, 0x200)),
            ("kind", is_text(Compare::Equal, "remote")),
            ("extended", Asks::There),
        ] {
            assert!(!passes(&engine, |built| field(built, name, asks.clone())), "{name} {asks:?}");
        }
    }

    #[test]
    fn a_part_the_language_works_out_is_asked_with_the_signal() {
        let twice = |built: &mut Builder| built.leaf(vec!["EngineSpeed".to_owned()], false, Arc::new(TwiceOver6000));
        let of_engine = |built: &mut Builder| {
            let id = field(built, "id", is(Compare::Equal, 0x123));
            Test::All(vec![id, twice(built)])
        };
        assert!(passes(&frame(0x123, &[0x00, 0x30, 0x01, 0x00]), of_engine), "3072 rpm");
        assert!(!passes(&frame(0x123, &[0x00, 0x20, 0x01, 0x00]), of_engine), "2048 rpm");
    }

    #[test]
    fn a_signal_the_frame_lacks_matches_no_comparison() {
        let motor = frame(0x200, &[0x10, 0x00]);
        let gear = |compare| move |built: &mut Builder| field(built, "Gear", is(compare, 1));
        let speed = |built: &mut Builder| field(built, "EngineSpeed", is(Compare::Equal, 16));
        assert!(passes(&motor, speed), "either message has the signal");
        assert!(!passes(&motor, gear(Compare::Equal)), "it has no gear");
        assert!(!passes(&motor, gear(Compare::Unequal)), "and none that differs");
        let not_first = |built: &mut Builder| Test::Not(Box::new(gear(Compare::Equal)(built)));
        assert!(passes(&motor, not_first), "what is not so matches");
    }
}
