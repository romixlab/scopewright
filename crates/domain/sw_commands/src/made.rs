//! `capture.create_tracks`, `append` and `finish`: tracks filled by a script or an agent (SCR-1). Each call that makes
//! tracks opens a run of its own, listed on its tape by an entry of the caller; the items are those of a script
//! ([ScriptItemOwned]), so the timeline, the table and the search tell them like any other.

use crate::edits::{Args, Made};
use crate::memory::{Room, room_for};
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{ActorId, ActorInfoOwned, ActorKind, EntryRef, LookupError, TAPE_NAME_MAX, TapeRun, TrackRef};
use sw_capture::TrackShape;
use sw_capture_api::{
    Appended, CaptureError, MADE_OPEN_MAX, MADE_TRACKS_MAX, MadeItemOwned, MadeValueOwned, NewTrackOwned, NewTracksOwned, TrackKind,
};
use sw_items::script::{FieldValueOwned, ScriptFieldOwned, ScriptItemOwned, TITLE_MAX, UNIT_MAX, Verdict};
use sw_session::{AddedBy, ItemError, Joins, MadeError, MadePayload, MadeRun, NewMade, Tape, TapeError, Tapes};
use sw_session_host::calls::{connection, cut, invalid};
use sw_session_host::lock::locked;
use sw_settings::Bytes;
use sw_track_reads::too_many;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::{DeserializeShrinkWrap as _, MaxLen, SerializeShrinkWrapOwned as _};
use ww_quantity::{DynQuantity, DynUnit, parse_quantity, same_quantity, whole_number};
use ww_si::exact_units::Unit;
use ww_si::units::Ratio;
use ww_si::{AnyQuantity, AnyQuantityOwned, Prefix};

/// What a command of made tracks answers.
type Reply<T> = Result<T, CallError<CaptureError>>;

/// The field of an item that holds its value.
const VALUE_FIELD: &str = "value";
/// Longest number written out in full in an item's title, in bytes; a longer one is written with an exponent.
const NUMBER_TEXT_MAX: usize = 24;
/// Made tracks leave one part in this many of the session's RAM limit free, for what is recorded beside them and for
/// the summaries and indexes the store writes with its pieces.
const FREE_PART: u64 = 8;

impl Made for MadeRun {
    fn entry(&self) -> EntryRef {
        self.entry
    }
}

/// Makes `tracks` on one run and answers a reference to each, in order.
pub(crate) fn create(process: &Arc<Process>, cx: &CallContext, tracks: &NewTracksOwned) -> Reply<MaxLen<Vec<TrackRef>, MADE_TRACKS_MAX>> {
    if tracks.tracks.is_empty() {
        return Err(invalid(0, "no track is named"));
    }
    if tracks.tape.as_ref().is_some_and(|name| name.trim().is_empty()) {
        return Err(invalid(0, "a tape name is not blank"));
    }
    let new = tracks.tracks.iter().zip(1..).map(|(track, nth)| new_made(track, nth)).collect::<Reply<Vec<_>>>()?;
    let make = |tapes: &mut Tapes, by: sw_session::Editor<'_>| {
        let joins = joins(tapes, tracks.tape.as_ref());
        tapes.make_tracks(by, joins, &new, MADE_OPEN_MAX)
    };
    let session = process.session(cx);
    let made = session.edit(cx, Args::FIRST, make, refused)?;
    // the caller may have left before the run was there to end
    end_left(&session);
    let refs = made.tracks.iter().map(|track| TrackRef { run: made.at.run, track: *track }).collect();
    Ok(MaxLen::new(refs).expect("one for each track asked for"))
}

/// Appends `items` to `track`: none when one does not fit the track, or all of them the session's memory.
pub(crate) fn append(process: &Arc<Process>, cx: &CallContext, track: TrackRef, items: &[MadeItemOwned]) -> Reply<Appended> {
    let session = process.session(cx);
    let caller = me(&session, cx)?;
    let actor = caller.id;
    let (shape, unit) = {
        let tapes = session.tapes();
        let made = tapes.made_track(track, actor).map_err(answer)?;
        (made.shape(), made.unit().to_owned())
    };
    let unit = TrackUnit::read(&unit).map_err(Error::internal)?;
    // The items are read without the lock of the tapes, which checks the actor and the order again.
    let payloads = items.iter().map(|item| payload(item, shape, &unit)).collect::<Reply<Vec<_>>>()?;
    fits(&session, &payloads)?;
    let added = (added_by(caller.kind), locked(&session.limits).added_max);
    let held = session.change_tapes(|tapes| tapes.append_made((track, actor), added, &payloads)).map_err(answer)?;
    Ok(Appended { track, items: held })
}

/// Ends the run `run` of tracks the caller made.
pub(crate) fn finish(process: &Arc<Process>, cx: &CallContext, run: TapeRun) -> Reply<()> {
    let session = process.session(cx);
    let actor = caller(&session, cx)?;
    let now = session.clock.now();
    session.change_tapes(|tapes| tapes.finish_made(run, actor, now)).map_err(answer)
}

/// Ends the runs of `session` whose actor left.
///
/// The actors are listed under the lock of the tapes: an older list would end the run of one that arrived meanwhile.
/// The actors never call back while they hold their own lock.
pub(crate) fn end_left(session: &Session) {
    let now = session.clock.now();
    session.change_tapes(|tapes| {
        let connected: Vec<ActorId> = session.actors.list().iter().map(|actor| actor.id).collect();
        tapes.finish_made_of_left(&connected, now);
    });
}

/// Refuses `payloads` that leave less than one part in [FREE_PART] of `session`'s RAM limit free. A session that writes
/// a file, or drops its oldest data, takes them; [Tapes::count_added] bounds what it takes in all.
fn fits(session: &Session, payloads: &[MadePayload]) -> Reply<()> {
    let memory_max = session.tapes().captures().memory_max();
    let free = memory_max.map_or(0, |max| max.get() / FREE_PART);
    let size = MadePayload::size(payloads).get();
    match room_for(session, Bytes::new(size.saturating_add(free))) {
        Room::Fits => Ok(()),
        Room::Spill => Err(Error::unavailable("the session's memory is nearly full: save the project, or spill it to disk").into()),
        Room::Full(_) => Err(Error::unavailable("the session's memory is nearly full, and it has no disk to go on").into()),
    }
}

/// The actor that calls.
fn caller(session: &Session, cx: &CallContext) -> Reply<ActorId> {
    Ok(me(session, cx)?.id)
}

/// The actor that calls, with what it is.
fn me(session: &Session, cx: &CallContext) -> Reply<ActorInfoOwned> {
    Ok(session.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?)
}

/// Whose use of the limit of what is added the calls of an actor of `kind` are told as.
pub(crate) fn added_by(kind: ActorKind) -> AddedBy {
    match kind {
        ActorKind::Agent => AddedBy::Agents,
        ActorKind::Person | ActorKind::Tool | ActorKind::Unknown(_) => AddedBy::Scripts,
    }
}

/// The tape named `name`, one to make when none has that name; the gathering tape without a name.
fn joins(tapes: &Tapes, name: Option<&MaxLen<String, TAPE_NAME_MAX>>) -> Joins {
    let Some(name) = name else { return Joins::Gathering };
    let named = tapes.list().iter().find(|tape| tape.name() == name);
    named.map_or_else(|| Joins::Own(Some(name.clone())), |tape: &Tape| Joins::Tape(tape.id()))
}

/// `track` as the session makes it; a refusal names it as track `nth` of the call, from 1.
fn new_made(track: &NewTrackOwned, nth: u32) -> Reply<NewMade> {
    let refuse = |why: &str| invalid(0, &format!("track {nth}: {why}"));
    if track.name.trim().is_empty() {
        return Err(refuse("its name is empty"));
    }
    let shape = match track.kind {
        TrackKind::Points => TrackShape::Points,
        TrackKind::Spans => TrackShape::Spans,
        TrackKind::Series => TrackShape::Series,
        TrackKind::State => TrackShape::State,
        TrackKind::Grid => return Err(refuse("a grid is made by an analysis alone")),
        TrackKind::Unknown(_) => return Err(refuse("a kind of a later version")),
    };
    let unit = track.unit.trim();
    if unit.len() > UNIT_MAX || TrackUnit::read(unit).is_err() {
        return Err(refuse(&format!("{} is no unit", cut(unit, UNIT_MAX))));
    }
    Ok(NewMade { name: track.name.trim().to_owned(), shape, unit: unit.to_owned() })
}

/// The answer to tracks not made for `error`, where the area has one.
fn refused(error: &ItemError) -> Option<CaptureError> {
    match error {
        ItemError::Tape(TapeError::TooManyOpen { max } | TapeError::TooMany { max } | TapeError::Full { max }) => Some(too_many(*max)),
        ItemError::Tape(TapeError::Unknown) => Some(CaptureError::Lookup { lookup: LookupError::UnknownTape }),
        _ => None,
    }
}

/// The answer to items not appended, or a run not finished, for `error`.
fn answer(error: MadeError) -> CallError<CaptureError> {
    match error {
        MadeError::NotMade => CallError::Api(CaptureError::NotMade),
        MadeError::NotOwner => Error::denied(error.to_string()).into(),
        MadeError::OutOfOrder => CallError::Api(CaptureError::OutOfOrder),
        MadeError::NoSpans | MadeError::Backward => CallError::Api(CaptureError::WrongValue),
        MadeError::Full(_) => Error::unavailable(error.to_string()).into(),
        MadeError::Store { .. } | MadeError::Tape(_) => {
            let cause = core::error::Error::source(&error).map(|cause| format!(": {cause}")).unwrap_or_default();
            Error::internal(format!("{error}{cause}")).into()
        }
    }
}

/// The unit of a track's values.
struct TrackUnit {
    /// One of it.
    one: DynQuantity,
    /// As the track was made with: "V"; empty for plain numbers.
    text: String,
}

impl TrackUnit {
    /// The unit `text` names; plain numbers when it is empty.
    fn read(text: &str) -> Result<Self, String> {
        let one = if text.is_empty() {
            DynQuantity::new(Prefix::Unit, whole_number(1), DynUnit::from_expr(&<Ratio as Unit>::EXPR))
        } else {
            parse_quantity(&format!("1 {text}"), None)?
        };
        // A point such as 1 °C is no unit: numbers on it do not scale.
        if one.value != whole_number(1) || one.origin.is_some() || one.to_si_f64().is_none() {
            return Err(format!("{text} is no unit"));
        }
        Ok(Self { one, text: text.to_owned() })
    }

    /// `quantity` as a number of this unit.
    fn number(&self, quantity: &AnyQuantityOwned) -> Reply<f64> {
        let given = resolved(quantity)?;
        if !same_quantity(&given.unit, &self.one.unit) {
            return Err(invalid(1, &format!("{} does not convert to {}", unit_text(&given), unit_text(&self.one))));
        }
        let number = if given.unit == self.one.unit && given.prefix == self.one.prefix {
            Some(given.value.to_f64())
        } else {
            given.to_si_f64().zip(self.one.to_si_f64()).map(|(given, one)| rounded(given / one))
        };
        number.filter(|number| number.is_finite()).ok_or(CallError::Api(CaptureError::WrongValue))
    }
}

/// `quantity` with its unit resolved.
fn resolved(quantity: &AnyQuantityOwned) -> Reply<DynQuantity> {
    let unread = |error| Error::internal(format!("the quantity does not encode: {error:?}"));
    let bytes = quantity.to_ww_bytes_owned().map_err(unread)?;
    let any = AnyQuantity::from_ww_bytes(&bytes).map_err(unread)?;
    Ok(DynQuantity::new(any.prefix, any.value, DynUnit::from_si_expr(&any.unit, &ww_si::units::TABLE)))
}

/// The unit of `quantity` with its prefix: "mA".
fn unit_text(quantity: &DynQuantity) -> String {
    let text = format!("{}{}", quantity.prefix.symbol(), quantity.unit.symbol());
    if text.is_empty() { "a plain number".to_owned() } else { text }
}

/// `number` to 15 digits, all an `f64` keeps for sure: 3300 mV is 3.3 V, not 3.3000000000000003 V.
fn rounded(number: f64) -> f64 {
    format!("{number:.14e}").parse().unwrap_or(number)
}

/// `item` as a track of `shape` and `unit` holds it.
fn payload(item: &MadeItemOwned, shape: TrackShape, unit: &TrackUnit) -> Reply<MadePayload> {
    let (title, value) = match &item.value {
        MadeValueOwned::Quantity(quantity) => {
            let number = unit.number(quantity)?;
            let unit = MaxLen::new(unit.text.clone()).expect("the track was made with a unit of at most UNIT_MAX");
            (number_text(number, &unit), FieldValueOwned::Number { value: number, unit })
        }
        MadeValueOwned::Text(text) => {
            if !matches!(shape, TrackShape::Points | TrackShape::State) {
                return Err(CallError::Api(CaptureError::WrongValue));
            }
            (text.to_string(), FieldValueOwned::Text(text.clone()))
        }
        MadeValueOwned::Unknown(_) => return Err(invalid(1, "a kind of value of a later version")),
    };
    let field = ScriptFieldOwned {
        name: MaxLen::new(VALUE_FIELD.to_owned()).expect("a short name"),
        value,
    };
    let told = ScriptItemOwned {
        title: MaxLen::new(cut(&title, TITLE_MAX).to_owned()).expect("cut to TITLE_MAX"),
        verdict: Verdict::Unchecked,
        values: MaxLen::new(vec![field]).expect("one value"),
        bytes: MaxLen::new(Vec::new()).expect("no bytes"),
    };
    let bytes = told.to_ww_bytes_owned();
    let bytes = bytes.map_err(|error| Error::internal(format!("the item does not encode: {error:?}")))?;
    Ok(MadePayload { start: item.at, end: item.end, bytes })
}

/// `number` with `unit` as an item's title.
fn number_text(number: f64, unit: &str) -> String {
    let mut text = number.to_string();
    if text.len() > NUMBER_TEXT_MAX {
        text = format!("{number:e}");
    }
    if unit.is_empty() { text } else { format!("{text} {unit}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::SIExprOwned;
    use ww_si::units::{Ampere, Volt};
    use ww_si::ww_numeric::NumericValue;

    fn quantity<U: Unit>(prefix: Prefix, value: f64) -> AnyQuantityOwned {
        AnyQuantityOwned {
            prefix,
            value: NumericValue::F64(value),
            unit: SIExprOwned::from(U::EXPR),
        }
    }

    #[test]
    fn a_quantity_converts_to_the_unit_of_its_track() {
        let volts = TrackUnit::read("V").expect("a unit");
        let number = |quantity| volts.number(&quantity).expect("a voltage");
        assert_eq!(number(quantity::<Volt>(Prefix::Milli, 500.0)), 0.5, "500 mV");
        assert_eq!(number(quantity::<Volt>(Prefix::Milli, 3300.0)), 3.3, "3300 mV, without a rounding error");
        assert_eq!(number(quantity::<Volt>(Prefix::Unit, 5.0)), 5.0, "5 V");
        let millis = TrackUnit::read("mV").expect("a unit with a prefix");
        assert_eq!(millis.number(&quantity::<Volt>(Prefix::Unit, 0.5)).expect("a voltage"), 500.0, "0.5 V in mV");
    }

    #[test]
    fn a_plain_number_fits_a_track_without_a_unit_only() {
        let plain = TrackUnit::read("").expect("plain numbers");
        assert_eq!(plain.number(&quantity::<Ratio>(Prefix::Unit, 7.0)).expect("a number"), 7.0, "a plain number");
        assert!(plain.number(&quantity::<Ampere>(Prefix::Unit, 7.0)).is_err(), "7 A is no plain number");
    }

    #[test]
    fn a_long_number_is_titled_with_an_exponent() {
        assert_eq!(number_text(0.5, "V"), "0.5 V", "a short number in full");
        assert_eq!(number_text(1e300, "V"), "1e300 V", "a long one with an exponent");
        assert_eq!(number_text(2.0, ""), "2", "a plain number without a unit");
    }
}
