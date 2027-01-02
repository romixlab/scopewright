//! A recording: the device streams it writes on a run of a tape, each on a track of its own. Each stream joins and
//! stops on its own; the recording runs until it is stopped as a whole.

use crate::run::{DeviceTrack, LiveTrack, Run, RunKind, Stretch};
use crate::stored::{runs_of, tape_items};
use crate::tape::Tape;
use crate::tape_error::TapeError;
use crate::tapes::{Joins, Tapes};
use crate::why::Stopped;
use std::collections::BTreeSet;
use sw_api_types::{RunId, SessionTime, TapeRun, TrackId, TrackRef};
use sw_capture::{CaptureError, Captures, FactRef, Tick, TickSpan};
use sw_device_capture::{DeviceSource, Input, Now, OpenStream, Recorder, RecorderTask};

/// The futures that write the streams of a recording, one per stream; the caller runs each.
pub type RecorderTasks = Vec<RecorderTask>;

impl Tapes {
    /// Starts recording `streams` at `start`. On the gathering tape it continues on the bench run when acts opened
    /// one, else it opens a run there; a tape of its own closes the bench run and opens a new tape. Each item is
    /// placed at the time its device took it, where the device's clock is known, else at the time it arrives, by
    /// `now`. The caller runs the futures, which write the items until their stream or the recording stops.
    ///
    /// # Errors
    ///
    /// [TapeError::Recording] while a recording runs, [TapeError::TooMany] or [TapeError::Full] when there is no room
    /// for the run, [TapeError::Capture] when the store refuses the run or a track. No run is left behind then.
    ///
    /// # Panics
    ///
    /// When the run it opened is on no tape, which the session never lets happen.
    pub fn start_recording(
        &mut self,
        start: SessionTime,
        joins: Joins,
        streams: Vec<OpenStream>,
        now: Now,
    ) -> Result<(TapeRun, RecorderTasks), TapeError> {
        if self.recording().is_some() {
            return Err(TapeError::Recording);
        }
        let bench = self.current;
        let (placed, opened) = match (&joins, bench) {
            (Joins::Gathering, Some(run)) => (self.tape_run(run).expect("the current run is on a tape"), false),
            _ => (self.open_run(joins, RunKind::Recording, start)?, true),
        };
        let work = match write(self.run_in_store(placed.run), start, streams, &now) {
            Ok(work) => work,
            Err(error) => {
                if opened {
                    self.drop_run(placed.run)?;
                }
                return Err(TapeError::Capture(error));
            }
        };
        if let Some(bench) = bench.filter(|_| opened) {
            self.close_run(bench, start)?;
        }
        self.current = Some(placed.run);
        self.recording = Some(start);
        self.moved.recording = true;
        Ok((placed, work))
    }

    /// Adds `streams` at `start` to the running recording, each on a track of its own; a stream stopped earlier in
    /// the recording goes on on its track. The caller runs the futures, as for [Tapes::start_recording].
    ///
    /// # Errors
    ///
    /// [TapeError::NotRecording] while nothing records; [TapeError::Capture] when the store refuses a track: none of
    /// `streams` records then.
    ///
    /// # Panics
    ///
    /// When the recording's run is on no tape, which the session never lets happen.
    pub fn join_recording(
        &mut self,
        start: SessionTime,
        streams: Vec<OpenStream>,
        now: Now,
    ) -> Result<(TapeRun, RecorderTasks), TapeError> {
        let (placed, _) = self.recording().ok_or(TapeError::NotRecording)?;
        let work = write(self.run_in_store(placed.run), start, streams, &now).map_err(TapeError::Capture)?;
        self.moved.recording = true;
        Ok((placed, work))
    }

    /// Stops the streams of the running recording that `which` picks, at `now` because of `why`: each track shows
    /// what it holds from where its stream joined up to `now`, and the recording goes on with the others. Gives the
    /// streams stopped; none while nothing records.
    ///
    /// # Panics
    ///
    /// When the recording's run is on no tape, which the session never lets happen.
    pub fn stop_streams(&mut self, (now, why): (SessionTime, Stopped), which: impl Fn(&DeviceSource) -> bool) -> Vec<DeviceSource> {
        let Some((placed, _)) = self.recording() else { return Vec::new() };
        let run = self.run_mut(placed.run);
        let picked = |live: &LiveTrack| run.devices.iter().any(|device| device.id == live.stretch.track && which(&device.source));
        let (stopped, kept): (Vec<LiveTrack>, Vec<LiveTrack>) = core::mem::take(&mut run.live).into_iter().partition(picked);
        run.live = kept;
        let sources = stopped.iter().filter_map(|live| run.devices.iter().find(|device| device.id == live.stretch.track));
        let sources: Vec<DeviceSource> = sources.map(|device| device.source.clone()).collect();
        let ended = crate::run::end(stopped);
        self.stops.note(placed.run, &ended, (now, why));
        self.show_ended(placed.run, ended, now);
        self.moved.recording |= !sources.is_empty();
        sources
    }

    /// The device streams the running recording writes; none while nothing records.
    pub fn recorded(&self) -> Vec<&DeviceSource> {
        let Some((placed, _)) = self.recording() else { return Vec::new() };
        let Some(run) = self.tapes.iter().find_map(|tape| tape.run(placed.run)) else {
            return Vec::new();
        };
        let live = run.live.iter().filter_map(|live| run.devices.iter().find(|device| device.id == live.stretch.track));
        live.map(|device| &device.source).collect()
    }

    /// Shows each of the `ended` stretches of `run` from where its stream joined up to `now`, the last item included,
    /// over what an earlier recording of its track showed there (TL-261), then takes back its open put: past `now`
    /// the track shows what it showed before.
    pub(crate) fn show_ended(&self, run: RunId, ended: Vec<Stretch>, now: SessionTime) {
        let clock = self.captures().session().key();
        for Stretch { track, since, open } in ended {
            let during = TickSpan::new(Tick(since.raw()), Tick(now.raw().saturating_add(1)));
            if let Some(Err(error)) = during.map(|span| self.captures().show_over(run, &[track], (clock, span))) {
                crate::tapes::not_shown(&error);
            }
            withdraw(self.captures(), open, track);
        }
    }
}

/// Writes `streams` on tracks of `run` from `start`, a recorder for each, and shows each track from `start` on while
/// its stream records; a stream stopped earlier on `run` goes on on its track.
///
/// # Errors
///
/// [CaptureError] when the store refuses a track: none of `streams` records then.
///
/// # Panics
///
/// When the run is not written, which the session never lets happen to the current run.
fn write(
    (run, captures): (&mut Run, &Captures),
    start: SessionTime,
    streams: Vec<OpenStream>,
    now: &Now,
) -> Result<RecorderTasks, CaptureError> {
    let before = run.live.len();
    let mut work = Vec::with_capacity(streams.len());
    for OpenStream { source, items, clock } in streams {
        let capture = run.capture.as_mut().expect("the current run is written");
        let (track, writer) = match capture.add_device(&source) {
            Ok(added) => added,
            Err(error) => {
                let added = run.live.split_off(before);
                crate::run::end(added)
                    .into_iter()
                    .for_each(|stretch| withdraw(captures, stretch.open, stretch.track));
                return Err(error);
            }
        };
        let name = format!("{} {}", source.role, source.stream.name);
        let (stamp, extent, entries) = (source.stamp(), source.extent.clone(), source.timed_entries());
        // the track of a delay has none of its own
        let is_metered = !sw_delay::is_track(&source.stream.name);
        let meter = is_metered.then(|| captures.delays().meter(&source.role, &source.stream.name, track));
        let input = Input { name, items, writer, clock, stamp, extent, entries, meter };
        let (recorder, task) = Recorder::new(vec![input], now.clone());
        work.push(task);
        let open = captures.show_open(run.id(), &[track], (captures.session().key(), Tick(start.raw())));
        let open = open.inspect_err(crate::tapes::not_shown).ok();
        run.live.push(LiveTrack { stretch: Stretch { track, since: start, open }, recorder });
        run.devices.retain(|before| before.id != track);
        run.devices.push(DeviceTrack { id: track, source });
    }
    Ok(work)
}

/// Takes back `open`, the put that showed `track` while its stream recorded.
fn withdraw(captures: &Captures, open: Option<FactRef>, track: TrackId) {
    if let Some(Err(error)) = open.map(|put| captures.withdraw(put, &[track])) {
        crate::tapes::not_shown(&error);
    }
}

impl Tapes {
    /// Drops every run no save took, such as a recording discarded: off its tape, off the timeline and hidden in
    /// the store. What it covered shows again, and no result over it shows; its bytes stay until the project is
    /// compacted. Call it once [Self::take_back] took back what moved runs between tapes.
    ///
    /// # Errors
    ///
    /// [TapeError::Capture] when the store does not hide a run; the runs before it are gone.
    pub fn drop_unsaved_runs(&mut self) -> Result<(), TapeError> {
        let saved = self.saved_runs();
        let is_unsaved = |run: &&Run| run.is_new || !saved.contains(&run.id());
        let unsaved: Vec<RunId> = self.list().iter().flat_map(Tape::runs).filter(is_unsaved).map(Run::id).collect();
        unsaved.into_iter().try_for_each(|run| self.drop_run(run))?;
        // an import taken back is no change to keep: a run whose undo a save holds stays for its redo
        let off: Vec<RunId> = self.off.iter().flat_map(Tape::runs).filter(is_unsaved).map(Run::id).collect();
        off.into_iter().try_for_each(|run| self.drop_off(run))
    }

    /// The runs of the tapes that no save took: those [Self::drop_unsaved_runs] drops.
    pub fn unsaved_runs(&self) -> BTreeSet<RunId> {
        let saved = self.saved_runs();
        let runs = self.list().iter().chain(&self.off).flat_map(Tape::runs);
        runs.filter(|run| run.is_new || !saved.contains(&run.id())).map(Run::id).collect()
    }

    /// The runs the project's file lists on a tape.
    fn saved_runs(&self) -> BTreeSet<RunId> {
        let state = self.captures().store().project().state();
        tape_items(&state).iter().flat_map(|(_, tape)| runs_of(tape)).map(|run| run.run).collect()
    }

    /// Why `track` does not record at `at`; `None` while it records, before it first did, and where this session does
    /// not know.
    pub fn why_stopped(&self, track: TrackRef, at: SessionTime) -> Option<Stopped> {
        if self.live_since(track).is_some_and(|since| since.raw() <= at.raw()) {
            return None;
        }
        self.stops.why(track, at)
    }

    /// The source `track` waits for while it records, as its device's role and stream: `pw0 · uart[0].received`;
    /// `None` for a track that does not record. Whether an item came already the store says.
    pub fn waits_for(&self, track: TrackRef) -> Option<String> {
        self.live_since(track)?;
        let (_, run) = self.run(track.run)?;
        let device = run.devices.iter().find(|device| device.id == track.track)?;
        Some(format!("{} · {}", device.source.role, device.source.stream.name))
    }

    /// Since when the running recording writes `track`; `None` where it does not.
    fn live_since(&self, TrackRef { run, track }: TrackRef) -> Option<SessionTime> {
        let (_, run) = self.run(run)?;
        run.live.iter().find(|live| live.stretch.track == track).map(|live| live.stretch.since)
    }
}
