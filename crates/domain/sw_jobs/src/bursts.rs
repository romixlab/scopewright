//! `session.find_bursts`: the bursts of a series track as a job (TL-15), and the named presets of their settings.
//!
//! The job is one of the analyses (module `analysis`): one result per series track, its run shown over its events track at
//! once, growing as bursts come. The presets come from the app's settings (`Commands::use_bursts_presets` of
//! `sw_commands`).

use crate::analysis::{self, Entry, Found, Kind, Stepped};
use crate::producer::bursts::{Bursts, Hysteresis};
use crate::work::{Host, Reply, UNREAD, settings_refused};
use eventfull_bursts::Error as BurstsError;
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_session_api::{BURSTS_MAX, BurstsInfo, BurstsPresetOwned, BurstsSettings, JobId, PRESETS_MAX, SessionError, Thresholds};
use wire_weaver::call::{CallError, Error};
use wire_weaver::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The bursts analysis.
pub(crate) static KIND: Kind<BurstsSettings> = Kind {
    path: "session.find_bursts",
    phase: "finding",
    task: "sw-bursts",
    producer: eventfull_bursts::PRODUCER,
    max: BURSTS_MAX,
    results: |work| &work.bursts,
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
    Some(Found::of(found.input, wire(found.settings)?, found.track, found.found))
}

/// Finds the bursts of `input` with `settings` as a job of `actor`, in place of a result found before.
pub fn start<H: Host>((session, actor): (&Arc<H>, ActorId), input: TrackRef, settings: BurstsSettings) -> Reply<JobId> {
    if let Some(why) = settings.refused() {
        return Err(settings_refused(why));
    }
    analysis::start(&KIND, (session, actor), (input, settings), |captures, options| {
        let bursts = Bursts::begin(captures.store(), (input.run, input.track), producer(settings), options);
        let bursts = bursts.map_err(|e| refused(&e))?;
        let track = bursts.track();
        Ok((bursts, track))
    })
}

/// Finds again the bursts a project's recipe names: its producer's `settings` in shrink_wrap bytes, over `input`.
pub(crate) fn again<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, settings: &[u8]) -> Reply<JobId> {
    let settings = crate::producer::bursts::BurstsSettings::from_ww_bytes_owned(settings).ok().and_then(wire);
    start(session, input, settings.ok_or_else(|| settings_refused(UNREAD))?)
}

/// The session's bursts results, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<BurstsInfo> {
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
pub fn drop_one<H: Host>(session: &H, input: TrackRef) -> Reply<()> {
    analysis::drop_one(&KIND, session, input)
}

/// Drops the bursts of the series tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The detector's settings for those of the wire.
fn producer(settings: BurstsSettings) -> crate::producer::bursts::BurstsSettings {
    let hysteresis = |t: Thresholds| Hysteresis { on: t.on, off: t.off };
    crate::producer::bursts::BurstsSettings {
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
fn wire(settings: crate::producer::bursts::BurstsSettings) -> Option<BurstsSettings> {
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
        BurstsError::Settings(_) | BurstsError::Rate(_) => settings_refused("settings out of range at the input's rate"),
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
pub fn presets(settings: &sw_settings::BurstsSettings) -> (Vec<BurstsPresetOwned>, Vec<PresetLeftOut>) {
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
