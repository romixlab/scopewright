//! What the timeline and the views of a track's events share (TL-18, TL-19): one view context on the session's clock,
//! so a row selected in a table, a range of bins in a histogram or an event hovered anywhere shows in every view.
//! A view of a track keeps the track it is bound to as a layout saves it, and reads its events through the decoders
//! the timeline draws them with.

use crate::decoders;
use eventfull_time::Clock;
use eventfull_view::ViewContext;
use eventfull_view::decode::{RunAt, TrackDecoder};
use eventfull_view::table::TableError;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::{EventReads, HeldRun, Store, StoreError};
use sw_capture::{Captures, ClockKey, Ticks};
use sw_commands::Commands;
use sw_jobs::Rate;

/// Where the shared context is kept in egui's memory.
fn context_id() -> egui::Id {
    egui::Id::new("sw_timeline_ui::linked")
}

/// The view context on `clock` that the views of `ctx` share: made at the first call, and made again for a session on
/// another clock.
pub fn view_context(ctx: &egui::Context, clock: ClockKey) -> ViewContext {
    ctx.data_mut(|data| {
        if let Some(kept) = data.get_temp::<ViewContext>(context_id()).filter(|kept| kept.clock() == clock) {
            return kept;
        }
        let made = ViewContext::new(clock);
        data.insert_temp(context_id(), made.clone());
        made
    })
}

/// The track a view of events is bound to, as a layout saves it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Bound {
    record: [u8; 16],
    nonce: u64,
    track: u64,
}

impl Bound {
    /// The track `source` names; `None` for a device or no source.
    pub(crate) fn of(source: Option<&WidgetSourceOwned>) -> Option<Self> {
        match source? {
            WidgetSourceOwned::Track(track) => Some(Self::from(*track)),
            WidgetSourceOwned::Device(_) | WidgetSourceOwned::Pair(_) | WidgetSourceOwned::Unknown(_) => None,
        }
    }

    /// The track.
    pub(crate) const fn track(self) -> TrackRef {
        TrackRef {
            run: RunId { record: self.record, nonce: self.nonce },
            track: TrackId(self.track),
        }
    }
}

impl From<TrackRef> for Bound {
    fn from(track: TrackRef) -> Self {
        Self {
            record: track.run.record,
            nonce: track.run.nonce,
            track: track.track.0,
        }
    }
}

/// An events track of the session's store, as a view reads it: its decoder, its label, the session's clock and
/// where the track's own clock stands on it.
pub(crate) struct Reading {
    pub(crate) store: Arc<Store>,
    pub(crate) track: TrackRef,
    pub(crate) decoder: TrackDecoder,
    pub(crate) label: String,
    pub(crate) clock: Clock,
    /// The ticks to add to a tick of the track to place it on the session's clock: none on the session's own, a
    /// file's start on a file's (FILE-13).
    pub(crate) shift: Ticks,
}

impl Reading {
    /// Events track `track` of the session of `commands`.
    ///
    /// # Errors
    ///
    /// The store fails a read, or `track` is no events track of single events or counts another clock than the
    /// session's or a file's.
    pub(crate) fn open(commands: &Commands, track: TrackRef) -> Result<Self, TableError> {
        let captures = commands.captures();
        let store = Arc::clone(captures.store());
        let clock = captures.clock().clone();
        let described = store.described(track.run)?;
        let def = described.track_by_id(track.track).ok_or(TableError::NotEvents(track.track))?;
        if !Rate::reads(&store, (track.run, track.track)) {
            return Err(TableError::NotEvents(track.track));
        }
        let counts = described.clocks.get(&def.clock.get()).map(Clock::key);
        let shift = shift_of(&captures, counts)?.ok_or(TableError::OtherClock { track: track.track, clock: counts })?;
        let held = store.read_run(track.run)?;
        let decoder = decoders(commands.describers()).for_run_track(&def.items, RunAt::new(track.run, &held));
        Ok(Self { store, track, decoder, label: def.label.clone(), clock, shift })
    }

    /// The run of the track, held for reading.
    pub(crate) fn held(&self) -> Result<HeldRun, StoreError> {
        self.store.read_run(self.track.run)
    }

    /// The reads of the track's events in `held`, its run.
    pub(crate) fn reads<'a>(&self, held: &'a HeldRun) -> Result<EventReads<'a>, StoreError> {
        held.chain_of(self.track.track).event_reads(self.track.track)
    }

    /// The context the views of `ctx` share, on the session's clock.
    pub(crate) fn context(&self, ctx: &egui::Context) -> ViewContext {
        view_context(ctx, self.clock.key())
    }
}

/// The ticks to add to a tick of clock `counts` to place it on the session's clock of `captures`: none on the session's
/// own, a file's start on a file's (FILE-13); `None` for another clock or none.
///
/// # Errors
///
/// [StoreError] when the project's clocks cannot be read.
pub(crate) fn shift_of(captures: &Captures, counts: Option<ClockKey>) -> Result<Option<Ticks>, StoreError> {
    Ok(match counts {
        Some(key) if key == captures.clock().key() || captures.is_file_clock(key)? => captures.placement().shift(key),
        _ => None,
    })
}

/// Why a table or histogram could not be read: the error of its build, or the one `failed` finds in what it shows.
pub(crate) fn error_of<S>(shown: Option<&Result<S, TableError>>, failed: impl Fn(&S) -> Option<&StoreError>) -> Option<String> {
    match shown? {
        Ok(shown) => failed(shown).map(ToString::to_string),
        Err(error) => Some(error.to_string()),
    }
}
