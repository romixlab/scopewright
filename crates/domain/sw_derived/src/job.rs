//! A table made from a track, as a job of its session.

use crate::asked::{Asked, Checked};
use crate::columns::RowClock;
use crate::error::{Broken, failed, why};
use crate::histogram::Numbers;
use crate::rows::{Along, copy};
use eventfull_core::{ClockKey, InputReadOwned};
use eventfull_dataset::{Condition, Conditions, Unit};
use eventfull_time::{Tick, TickSpan, Ticks};
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::derive::{Shown, item_of, shown};
use sw_data::import::{ImportError, Report, SinkError, TableSink as _};
use sw_data::tables::{Place, StoreSink};
use sw_data_api::DeriveWhatOwned;
use sw_export::Opened;
use sw_export::api::{FactOwned, ScalarOwned};
use sw_imports::{GoOn, ImportHost, Making, NotBegun, make};
use sw_items::derived_table::DerivedTableOwned;
use sw_session_api::JobId;
use ww_si::{Nanos, Ppm};

/// The tables made from tracks.
const DERIVING: Making = Making {
    command: "data.derive",
    task: "sw-derive",
    doing: "reading the track",
    broke_off: || failed(Broken::Off),
    why,
};
/// What a spectrum says of how it was computed, by the names an export gives, and the names of the conditions.
const COMPUTED: [(&str, &str); 3] = [("Sample rate", "sample rate"), ("FFT size", "FFT size"), ("Window", "window")];

/// Makes the table `asked` for as a job of `actor`; `checked` is what [check](crate::check) let through.
///
/// # Errors
///
/// [NotBegun]; what goes wrong later is in the job.
pub fn derive(host: &Arc<dyn ImportHost>, actor: ActorId, asked: Asked, checked: Checked) -> Result<JobId, NotBegun> {
    let store = Arc::clone(asked.captures.store());
    make(host, &store, (DERIVING, actor), move |host, go| asked.make(host, (actor, &checked), go))
}

/// The span a table is of.
struct Over {
    /// What the times of the rows are on: the track's clock, which its recordings define. That of the session may have none yet.
    clock: ClockKey,
    /// What a time on the track's clock takes to be one of the session.
    shift: Ticks,
    /// The recordings that show there.
    shown: Shown,
    /// In session time.
    span: TickSpan,
}

/// `at` moved by `by`, held within the times there are.
fn moved(at: Tick, by: i64) -> Tick {
    Tick(at.0.saturating_add(by))
}

impl Asked {
    fn make(&self, host: &Arc<dyn ImportHost>, (actor, checked): (ActorId, &Checked), go: GoOn<'_>) -> Result<Vec<String>, ImportError> {
        // before the rows: what is recorded meanwhile makes the table stale, also where some of it is in
        let over = self.over()?;
        let mut opened = self.open(&checked.rows).map_err(failed)?;
        let mut sink = self.sink(host, (actor, checked), &over, &opened)?;
        let range = Some(over.span);
        if let DeriveWhatOwned::Histogram { field, bins } = &self.new.what {
            let field = field.as_ref().map(|field| field.as_str());
            let numbers = Numbers { asked: self, what: &checked.rows, field, span: range };
            numbers.write(opened, *bins, &mut sink, go)?;
        } else {
            let along = Along::of(&opened, range);
            let times = RowClock { clock: over.clock, shift: over.shift };
            copy((&mut opened, along), &self.new.what, times, &mut sink, go)?;
        }
        // asked once more: from here on the table is there
        if go(Some(Ppm::new(1_000_000))).is_break() {
            return Err(ImportError::Cancelled);
        }
        sink.whole(&Report::default()).map_err(ImportError::Sink)?;
        StoreSink::list(core::slice::from_mut(&mut sink)).map_err(ImportError::Sink)?;
        Ok(vec![sink.kept().path])
    }

    /// What the table is over: the span asked for, or all that the track shows now.
    fn over(&self) -> Result<Over, ImportError> {
        let store = self.captures.store();
        let track = self.new.track.track;
        let nothing = || failed(Broken::Nothing("the track holds nothing over the span"));
        let lane = store.timeline().and_then(|timeline| timeline.track(track)).map_err(failed)?;
        let placed = lane.clock.and_then(|clock| Some((clock, self.captures.placement().shift(clock)?)));
        let (clock, shift) = placed.unwrap_or_else(|| (self.captures.session().key(), Ticks(0)));
        let asked = self.new.range.and_then(|range| TickSpan::new(Tick(range.start.raw()), Tick(range.end.raw())));
        let back = shift.0.saturating_neg();
        let on_track = asked.and_then(|span| TickSpan::new(moved(span.start(), back), moved(span.end(), back)));
        let shown = shown(store, track, on_track).map_err(failed)?;
        let reach = shown.reach.ok_or_else(nothing)?;
        // the end of a range is the first time after it
        let whole = TickSpan::new(moved(reach.start(), shift.0), moved(reach.end(), shift.0.saturating_add(1)));
        let span = asked.or(whole).ok_or_else(nothing)?;
        Ok(Over { clock, shift, shown, span })
    }

    /// Where the rows go: a table whose run says what it was made from.
    fn sink(
        &self,
        host: &Arc<dyn ImportHost>,
        (actor, checked): (ActorId, &Checked),
        over: &Over,
        opened: &Opened,
    ) -> Result<StoreSink, ImportError> {
        let new = &self.new;
        let made = DerivedTableOwned {
            run: new.track.run,
            track: new.track.track,
            start: Nanos::new(over.span.start().0),
            end: Nanos::new(over.span.end().0),
            is_whole: new.range.is_none(),
            shift: Nanos::new(over.shift.0),
            what: checked.what.clone(),
            shown: over.shown.first.clone(),
            shown_left_out: over.shown.left_out,
        };
        let mut maker = host.maker(actor);
        for one in made.shown.iter() {
            if maker.record.inputs.iter().all(|input| input.run != one.run) {
                maker.record.inputs.push(InputReadOwned { run: one.run, tracks: Vec::new(), last_close: None });
            }
        }
        let item = item_of(&made).ok_or_else(|| failed(Broken::TooLarge("its fields have too many names for its record")))?;
        maker.record.application = Some(item);
        let refused = |error| ImportError::Sink(SinkError::Refused(error));
        let place = Place {
            path: new.path.0.as_str().to_owned(),
            conditions: Conditions::new(conditions(opened, &new.what)).map_err(refused)?,
            note: new.note.as_str().to_owned(),
            replace: new.replace,
        };
        let disk = Arc::clone(host);
        let sink = StoreSink::new(self.captures.store(), place, maker).with_room(move || Ok(disk.room()));
        Ok(sink.held_to(self.seen))
    }
}

/// What holds for all of the table made of `opened`: its track, and how a spectrum was computed.
fn conditions(opened: &Opened, what: &DeriveWhatOwned) -> Vec<Condition> {
    let track = opened.source().track();
    let mut conditions = vec![Condition::text("track", &track.name)];
    if let DeriveWhatOwned::Histogram { field: Some(field), .. } = what {
        conditions.push(Condition::text("field", field));
    }
    if matches!(what, DeriveWhatOwned::Spectrum { .. }) {
        let fact = |of: &str| track.facts.iter().find(|fact| fact.name == of);
        conditions.extend(COMPUTED.iter().filter_map(|(of, name)| condition(name, fact(of)?)));
    }
    conditions
}

/// The condition `name` that says `fact`; `None` for one that is neither a number nor a text.
fn condition(name: &str, fact: &FactOwned) -> Option<Condition> {
    let number = |value: f64| Condition::number(name, value, Unit::from(fact.unit.as_str()).symbol());
    Some(match &fact.value {
        ScalarOwned::Int(value) => number(*value as f64),
        ScalarOwned::Ratio { num, den } => number(*num as f64 / *den as f64),
        ScalarOwned::F64(value) => number(*value),
        ScalarOwned::Text(text) => Condition::text(name, text),
        _ => return None,
    })
}
