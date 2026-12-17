//! `session.find_bursts`: the bursts of a series track as a job (TL-15), and the named presets of their settings.
//!
//! The job is an analysis of [crate::analysis]: one result per series track, its run shown over its events track at
//! once, growing as bursts come. The presets come from the app's settings ([crate::Commands::use_bursts_presets]).

use crate::analysis::{self, Entry, Found, Kind, Reply, Results, Stepped};
use crate::calls::invalid;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{RunId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_capture::{Bursts, BurstsError, Hysteresis};
use sw_session_api::{BURSTS_MAX, BurstsInfo, BurstsPresetOwned, BurstsSettings, JobId, PRESETS_MAX, SessionError, Thresholds};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The session's bursts results.
pub(crate) type List = Results<BurstsSettings>;

/// The bursts analysis.
static KIND: Kind<BurstsSettings> = Kind {
    path: "session.find_bursts",
    phase: "finding",
    task: "sw-bursts",
    max: BURSTS_MAX,
    results: |session| &session.bursts,
    found,
};

impl analysis::Producer for Bursts {
    type Error = BurstsError;

    fn run(&self) -> RunId {
        Self::run(self)
    }

    fn written(&self) -> u64 {
        self.found()
    }

    fn step(&mut self) -> Result<Stepped, BurstsError> {
        let read = Self::step(self)?;
        Ok(Stepped::of(read.read, read.sealed))
    }

    fn finish(self) -> Result<u64, BurstsError> {
        let found = self.found();
        Self::finish(self).map(|_| found)
    }
}

/// The bursts result run `run` of `store` holds; `None` for another run or settings the wire cannot say.
fn found(store: &Store, run: RunId) -> Option<Found<BurstsSettings>> {
    let found = Bursts::of_run(store, run)?;
    Some(Found {
        input: TrackRef { run: found.input.0, track: found.input.1 },
        settings: wire(found.settings)?,
        output: found.track,
        written: found.found,
    })
}

/// Finds the bursts of `input` with `settings` as a job, in place of a result found before.
pub(crate) fn start(session: &Arc<Session>, cx: &CallContext, input: TrackRef, settings: BurstsSettings) -> Reply<JobId> {
    if let Some(why) = settings.refused() {
        return Err(invalid(1, why));
    }
    analysis::start(&KIND, session, cx, (input, settings), |captures, options| {
        let bursts = Bursts::begin(captures.store(), (input.run, input.track), producer(settings), options);
        let bursts = bursts.map_err(|e| refused(&e))?;
        let track = bursts.track();
        Ok((bursts, track))
    })
}

/// The session's bursts results, of its store now.
pub(crate) fn list(session: &Session) -> Vec<BurstsInfo> {
    analysis::list(&KIND, session, info)
}

/// What `session.bursts` says of `entry`.
fn info(entry: &Entry<BurstsSettings>) -> BurstsInfo {
    BurstsInfo {
        input: entry.input,
        settings: entry.settings,
        job: entry.job,
        found: Count::new(entry.written),
        output: entry.output,
    }
}

/// Drops the bursts of `input`: their job is cancelled and their run hidden.
pub(crate) fn drop_one(session: &Session, input: TrackRef) -> Reply<()> {
    analysis::drop_one(&KIND, session, input)
}

/// Drops the bursts of the series tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs(session: &Session, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The detector's settings for those of the wire.
fn producer(settings: BurstsSettings) -> sw_capture::BurstsSettings {
    let hysteresis = |t: Thresholds| Hysteresis { on: t.on, off: t.off };
    sw_capture::BurstsSettings {
        channel: settings.channel,
        short: settings.short,
        long: settings.long,
        level: settings.level.map(hysteresis),
        ratio: settings.ratio.map(hysteresis),
        gap: settings.gap,
        longest: settings.longest,
        fft: settings.fft.get(),
    }
}

/// The wire's settings for those of the detector; `None` for those the wire refuses.
fn wire(settings: sw_capture::BurstsSettings) -> Option<BurstsSettings> {
    let thresholds = |h: Hysteresis| Thresholds { on: h.on, off: h.off };
    let wire = BurstsSettings {
        channel: settings.channel,
        short: settings.short,
        long: settings.long,
        level: settings.level.map(thresholds),
        ratio: settings.ratio.map(thresholds),
        gap: settings.gap,
        longest: settings.longest,
        fft: Count::new(settings.fft),
    };
    wire.refused().is_none().then_some(wire)
}

/// The answer to bursts that did not begin.
fn refused(error: &BurstsError) -> CallError<SessionError> {
    analysis::failed(&KIND, error);
    match error {
        BurstsError::Input(_) => CallError::Api(SessionError::NotSeries),
        BurstsError::Settings(_) | BurstsError::Rate(_) => invalid(1, "settings out of range at the input's rate"),
        other => Error::internal(other.to_string()).into(),
    }
}

/// A preset of the app's settings that `session.bursts_presets` leaves out, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetLeftOut {
    /// Its name.
    pub name: String,
    /// Why it is left out.
    pub why: &'static str,
}

impl core::fmt::Display for PresetLeftOut {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "the bursts preset {:?} is left out: {}", self.name, self.why)
    }
}

/// The presets of `settings` the command API lists, the first [PRESETS_MAX] it takes, and those it leaves out.
pub(crate) fn presets(settings: &sw_settings::BurstsSettings) -> (Vec<BurstsPresetOwned>, Vec<PresetLeftOut>) {
    let mut taken = Vec::new();
    let mut left_out = Vec::new();
    for preset in &settings.presets {
        let why = match preset_of(preset) {
            Ok(_) if taken.len() >= PRESETS_MAX => "past the presets the menu holds",
            Ok(wire) => {
                taken.push(wire);
                continue;
            }
            Err(why) => why,
        };
        left_out.push(PresetLeftOut { name: preset.name.clone(), why });
    }
    (taken, left_out)
}

/// The command API's preset for `preset` of the settings; why it is refused.
fn preset_of(preset: &sw_settings::BurstsPreset) -> Result<BurstsPresetOwned, &'static str> {
    let Ok(name) = MaxLen::new(preset.name.clone()) else {
        return Err("its name is over 64 bytes");
    };
    let thresholds = |t: sw_settings::Thresholds| Thresholds { on: t.on, off: t.off };
    let settings = BurstsSettings {
        channel: preset.channel,
        short: preset.short,
        long: preset.long,
        level: preset.level.map(thresholds),
        ratio: preset.ratio.map(thresholds),
        gap: preset.gap,
        longest: preset.longest,
        fft: preset.fft,
    };
    match settings.refused() {
        Some(why) => Err(why),
        None => Ok(BurstsPresetOwned { name, settings }),
    }
}
