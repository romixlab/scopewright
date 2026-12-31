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
            Of::Told | Of::Packets => tell_told(&mut found, opened, &item),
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
    use sw_script_rhai::Rhai;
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

    /// Whether the frame passes `text`, by the language of the scripts.
    fn passes(text: &str, payload: &[u8]) -> bool {
        let fields = Fields::can(Some(Arc::new(sw_dbc::parse(ENGINE.as_bytes()))));
        let rule = fields.kept(text, Some(&Rhai)).expect("the text is a filter");
        let (Rule::Items(filter), Of::Can(database)) = (&rule, &fields.of) else {
            panic!("frames are judged as items")
        };
        let mut found = filter.found();
        assert!(tell_frame(&mut found, payload, database.as_deref()), "the frame reads");
        filter.holds(&found)
    }

    #[test]
    fn a_frame_is_judged_by_its_identifier_and_its_signals() {
        // 0x3000 / 4 is 3072 rpm, in Drive
        let engine = frame(0x123, &[0x00, 0x30, 0x01, 0x00]);
        for text in [
            "id == 0x123 && EngineSpeed > 3000",
            "Engine.EngineSpeed == 3072",
            "name == \"Engine\"",
            "Gear == \"Drive\"",
            "Gear == 1",
            "Gear != \"Park\"",
            "id in 0x100..=0x1FF && length == 4",
            "!extended",
            "id == 0x123 && EngineSpeed * 2 > 6000",
        ] {
            assert!(passes(text, &engine), "{text}");
        }
        for text in [
            "EngineSpeed > 3072",
            "Motor.EngineSpeed > 0",
            "Gear != 1",
            "Gear != \"Drive\"",
            "id == 0x200",
            "kind == \"remote\"",
        ] {
            assert!(!passes(text, &engine), "{text}");
        }
    }

    #[test]
    fn a_signal_the_frame_lacks_matches_no_comparison() {
        let motor = frame(0x200, &[0x10, 0x00]);
        assert!(passes("EngineSpeed == 16", &motor), "either message has the signal");
        assert!(!passes("Gear == 1", &motor), "it has no gear");
        assert!(!passes("Gear != 1", &motor), "and none that differs");
        assert!(passes("!(Gear == 1)", &motor), "what is not so matches");
    }

    #[test]
    fn a_name_no_field_has_is_refused_at_its_place() {
        let fields = Fields::can(None);
        let error = fields.check("id == 1 && EngineSpeed > 3000", Some(&Rhai)).expect_err("no file names the signal");
        assert_eq!(error.at().get(), 11);
        assert!(fields.check("id == 1", Some(&Rhai)).is_ok(), "the frame's own fields are there without a file");
        assert!(fields.check("id == 1", None).is_err(), "an app without scripts reads no expression");
    }

    #[test]
    fn packets_take_both_languages_and_the_better_error() {
        let fields = Fields::packets();
        for text in ["tcp.port == 443", "dns or icmp", "ip.addr == 192.0.2.0/24", "tcp.port in [80, 443]"] {
            assert!(fields.check(text, Some(&Rhai)).is_ok(), "{text}");
        }
        let error = fields.check("tcp.port == 443 && tcp.prot == 1", Some(&Rhai)).expect_err("no such field");
        assert_eq!(error.at().get(), 19);
    }

    #[test]
    fn every_example_is_a_filter_and_every_name_is_offered_once() {
        let database = Arc::new(sw_dbc::parse(ENGINE.as_bytes()));
        for fields in [Fields::packets(), Fields::can(None), Fields::can(Some(database))] {
            for text in fields.examples() {
                fields.check(&text, Some(&Rhai)).unwrap_or_else(|error| panic!("{text}: {error}"));
            }
            let mut names: Vec<&str> = fields.offered().iter().map(|offered| offered.name.as_str()).collect();
            let all = names.len();
            names.sort_unstable();
            names.dedup();
            assert_eq!(names.len(), all);
        }
    }
}
