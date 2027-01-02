//! `session.analyses.start` of bursts: the bursts of a series track as a job (TL-15), and the named presets of their
//! settings.
//!
//! The job is one of the analyses (module `analysis`): a result per run of a series track, a part of its lane, its run
//! shown over its events track at once, growing as bursts come. The presets come from the app's settings
//! (`Commands::use_bursts_presets` of
//! `sw_commands`).

use crate::analysis::{self, Entry, Kind, Stepped};
use crate::offer::Offer;
use crate::work::{Host, Reply, settings_refused};
use eventfull_bursts::Error as BurstsError;
use std::sync::Arc;
use sw_analyses_api::{
    AnalysisPresetOwned, AnalysisSettingsOwned, BURSTS_MAX, BurstsInfo, BurstsSettings, Db, PRESETS_MAX, ResultLane, Thresholds,
};
use sw_api_types::{ActorId, RunId, TimeRange, TrackRef};
use sw_capture::TickSpan;
use sw_capture::eventfull_store::Store;
use sw_producers::Recorded;
use sw_producers::bursts::{Bursts, Hysteresis};
use sw_producers::series::Series;
use sw_session_api::{JobId, SessionError};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Micros, Nanos};

/// The id of Analyse ▸ Bursts.
pub const BURSTS: &str = "analyse.bursts";
/// What the ids of a bursts lane's entries start with.
pub const PREFIX: &str = "bursts.";
/// The id of Compute on a bursts lane: the parts of the runs that wait (TL-244).
pub const COMPUTE: &str = "bursts.compute";
/// The id of Remove on a bursts lane.
pub const REMOVE: &str = "bursts.remove";
/// The id of the entry that drops the ratio criterion.
const NO_RATIO: &str = "bursts.ratio-on.none";
/// The ratios a burst starts at that the menu offers, in tenths of a dB.
const RATIOS_ON: [i16; 6] = [60, 90, 120, 150, 180, 240];
/// The ratios a burst ends under that the menu offers, in tenths of a dB.
const RATIOS_OFF: [i16; 5] = [0, 30, 60, 90, 120];
/// The envelope's time constants the menu offers.
const SHORTS: [u32; 6] = [100, 250, 500, 1_000, 2_000, 5_000];
/// The background's time constants the menu offers.
const LONGS: [u32; 6] = [100_000, 250_000, 500_000, 1_000_000, 2_000_000, 5_000_000];
/// The gaps the menu offers.
const GAPS: [u32; 7] = [1_000, 2_000, 3_000, 5_000, 10_000, 20_000, 50_000];
/// Most channels the menu lists; `session.analyses.start` takes any.
const CHANNELS_MAX: u32 = 64;

/// The name of a bursts job's task.
pub const TASK: &str = "sw-bursts";

/// The bursts analysis.
pub(crate) static KIND: Kind<BurstsSettings> = Kind {
    path: "session.analyses.start",
    phase: "finding",
    task: TASK,
    producer: eventfull_bursts::PRODUCER,
    max: BURSTS_MAX,
    results: |work| &work.bursts,
    found: analysis::found::<Bursts>,
    save: |settings| settings.bursts.save,
    added: |settings| settings.bursts.added,
    reads: |store, input| Series::of_numbers(store, (input.run, input.track)).is_some(),
    live: false,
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
        Ok(Stepped::of(read.read, read.held))
    }

    fn show(&mut self) -> Result<(), BurstsError> {
        Self::show(self).map_err(BurstsError::Store)
    }

    fn finish(self) -> Result<u64, BurstsError> {
        let found = self.found();
        Self::finish(self).map(|_| found)
    }
}

impl analysis::Recording for Bursts {
    type Settings = sw_producers::bursts::BurstsSettings;
    type Wire = BurstsSettings;

    fn recorded(store: &Store, run: RunId) -> Option<Recorded<sw_producers::bursts::BurstsSettings>> {
        Self::of_run(store, run)
    }

    fn read(settings: &sw_producers::bursts::BurstsSettings) -> Option<TickSpan> {
        settings.span
    }

    fn wire(settings: sw_producers::bursts::BurstsSettings) -> Option<(ResultLane, BurstsSettings)> {
        wire(settings)
    }
}

/// Finds the bursts of lane `lane` of `input`'s track with `settings` as jobs of `actor`, a part per run on it
/// (TL-244): the parts it lacks with its own settings, else every part anew. No lane: a new one beside those the track
/// has (TL-249), over `span` alone where one is given (TL-255). The job of `input`'s part.
pub fn start<H: Host>(
    session: (&Arc<H>, ActorId),
    (input, lane, span): (TrackRef, Option<ResultLane>, Option<TimeRange>),
    settings: BurstsSettings,
) -> Reply<JobId> {
    analysis::lane::start(&KIND, session, (input, (lane, span), settings), part)
}

/// Finds the bursts of `input`'s run alone, a part of lane `lane` over `span`, in place of a result found before.
pub(crate) fn part<H: Host>(
    (session, actor): (&Arc<H>, ActorId),
    input: TrackRef,
    (lane, span, settings): (ResultLane, Option<TimeRange>, BurstsSettings),
) -> Reply<JobId> {
    if let Some(why) = settings.refused() {
        return Err(settings_refused(why));
    }
    analysis::start(&KIND, (session, actor), (input, (lane, span), settings), |captures, options, window| {
        let settings = (producer(settings, (lane, window.read)), options);
        let bursts = Bursts::begin(captures.store(), (input.run, input.track), settings, window.range);
        let bursts = bursts.map_err(|e| refused(&e))?;
        let track = bursts.track();
        Ok((bursts, track))
    })
}

/// Finds again the part of a lane a project's recipe names: its producer's `settings` in shrink_wrap bytes, over
/// `input`, on the lane they name.
pub(crate) fn again<H: Host>(session: (&Arc<H>, ActorId), input: TrackRef, settings: &[u8]) -> Reply<JobId> {
    let read = |settings: &sw_producers::bursts::BurstsSettings| settings.span;
    let (lane, span, settings) = analysis::span::of_recipe_settings(&**session.0, (input.run, settings), (read, wire))?;
    part(session, input, (lane, span, settings))
}

/// The session's bursts results, of its store now.
pub fn list<H: Host>(session: &H) -> Vec<BurstsInfo> {
    analysis::list(&KIND, session, info)
}

/// What `session.analyses.list` says of `entry`.
// spirit-level: allow(near-duplicate-fns) each kind's info is its own contract type, the burst groups' alike in shape
fn info(entry: &Entry<BurstsSettings>) -> BurstsInfo {
    BurstsInfo {
        input: entry.input,
        lane: entry.lane,
        settings: entry.settings,
        job: entry.job,
        found: Count::new(entry.written),
        span: entry.span,
        output: entry.output,
    }
}

/// Drops lane `lane` of the bursts of `input`'s track, every part: their jobs are cancelled and their runs hidden.
pub fn drop_one<H: Host>(session: &H, (input, lane): (TrackRef, ResultLane)) -> Reply<()> {
    analysis::drop_one(&KIND, session, (input, lane))
}

/// Drops the bursts of the series tracks of `runs`, the runs of a tape removed.
pub(crate) fn drop_of_runs<H: Host>(session: &H, runs: &[RunId]) {
    analysis::drop_of_runs(&KIND, session, runs);
}

/// The entry Analyse ▸ Bursts of a series lane; bursts found again beside those it has are a lane of their own
/// (TL-249).
pub fn analyse_entry() -> Offer {
    Offer {
        id: BURSTS.to_owned(),
        label: "Bursts".to_owned(),
        hover: "Finds the bursts of this series in the background (cracks, clicks, hits), as an events lane right under \
                it: a span per burst, with its peak, rise, energy and centroid. Its thresholds and presets are in that \
                lane's menu. Bursts found again beside those it has are a lane of their own, with their own settings."
            .to_owned(),
        off: None,
        menu: vec![crate::offer::ANALYSE.to_owned()],
        checked: None,
    }
}

/// An entry of a bursts lane's submenu before it is checked against the session: its id, label, hover, submenu and
/// whether it holds.
struct Choice {
    /// The entry's id, from [`PREFIX`].
    id: String,
    /// What the entry reads.
    label: String,
    /// What it does, in words.
    hover: String,
    /// The submenu it is in.
    menu: &'static str,
    /// Whether the lane's settings are its own: the entry is ticked.
    holds: bool,
}

/// A bursts lane's entries: its thresholds, ticked where they hold, the presets, and Remove. `channels`: the
/// input's channels, `None` where its run cannot be read.
pub fn settings_entries(bursts: &BurstsInfo, presets: &[AnalysisPresetOwned], running: bool, channels: Option<u32>) -> Vec<Offer> {
    let now = bursts.settings;
    let again = if running {
        "They are being found: a change starts again."
    } else {
        "A change finds them again."
    };
    let choices = ratio_choices(now).into_iter().chain(time_choices(now)).chain(channel_choices(now, channels));
    let mut entries: Vec<Offer> = choices
        .map(|choice| Offer {
            off: changed(now, &choice.id, presets).map_or_else(
                || Some("No ratio criterion: choose where a burst starts first".to_owned()),
                |next| entry_refused(next, channels),
            ),
            id: choice.id,
            label: choice.label,
            hover: format!("{} {again}", choice.hover),
            menu: vec![choice.menu.to_owned()],
            checked: Some(choice.holds),
        })
        .collect();
    entries.extend(preset_entries(now, presets, (running, channels)));
    entries.push(Offer {
        id: REMOVE.to_owned(),
        label: "Remove bursts".to_owned(),
        hover: "Stops finding them and takes their lane off the timeline; Analyse › Bursts on the series finds them again".to_owned(),
        off: None,
        menu: Vec::new(),
        checked: None,
    });
    entries
}

/// The entries of the Ratio on and Ratio off submenus of a lane with settings `now`.
fn ratio_choices(now: BurstsSettings) -> Vec<Choice> {
    let ratio = now.ratio;
    let ons = offered(&RATIOS_ON, ratio.map(|r| r.on.get())).into_iter().map(|on| Choice {
        id: format!("bursts.ratio-on.{on}"),
        label: db(on),
        hover: format!("A burst starts where its envelope is {} over the background.", db(on)),
        menu: "Ratio on",
        holds: ratio.is_some_and(|r| r.on.get() == on),
    });
    let none = Choice {
        id: NO_RATIO.to_owned(),
        label: "None".to_owned(),
        hover: "No ratio criterion: the level alone decides.".to_owned(),
        menu: "Ratio on",
        holds: ratio.is_none(),
    };
    let offs = offered(&RATIOS_OFF, ratio.map(|r| r.off.get())).into_iter().map(|off| Choice {
        id: format!("bursts.ratio-off.{off}"),
        label: db(off),
        hover: format!("A burst may end where its envelope falls under {} over the background.", db(off)),
        menu: "Ratio off",
        holds: ratio.is_some_and(|r| r.off.get() == off),
    });
    ons.chain([none]).chain(offs).collect()
}

/// The entries of the Short window, Long window and Min gap submenus of a lane with settings `now`.
fn time_choices(now: BurstsSettings) -> Vec<Choice> {
    let menus: [(&str, &'static str, &[u32], Micros<u32>, fn(&str) -> String); 3] = [
        ("short", "Short window", &SHORTS, now.short, |t| {
            format!("The envelope averages the signal's power over {t}: shorter follows faster clicks.")
        }),
        ("long", "Long window", &LONGS, now.long, |t| {
            format!("The background averages the power over {t}; no burst starts this long after the start.")
        }),
        ("gap", "Min gap", &GAPS, now.gap, |t| {
            format!("A burst ends after {t} under its off thresholds: closer bursts are one.")
        }),
    ];
    menus
        .into_iter()
        .flat_map(|(kind, menu, values, now, hover)| {
            offered(values, Some(now.get())).into_iter().map(move |value| {
                let words = time(Micros::new(value));
                Choice {
                    id: format!("bursts.{kind}.{value}"),
                    hover: hover(&words),
                    label: words,
                    menu,
                    holds: now.get() == value,
                }
            })
        })
        .collect()
}

/// The entries of the Channel submenu of a lane with settings `now` over an input of `channels`.
fn channel_choices(now: BurstsSettings, channels: Option<u32>) -> Vec<Choice> {
    let listed = channels.unwrap_or(0).min(CHANNELS_MAX);
    (0..listed)
        .chain((now.channel >= listed).then_some(now.channel))
        .map(|channel| Choice {
            id: format!("bursts.channel.{channel}"),
            label: format!("Channel {channel}"),
            hover: format!("Reads channel {channel} of the series, counted from 0."),
            menu: "Channel",
            holds: now.channel == channel,
        })
        .collect()
}

/// The entries of the Presets submenu: one per preset of the app's settings, ticked where the lane's settings are
/// its own.
fn preset_entries(now: BurstsSettings, presets: &[AnalysisPresetOwned], (running, channels): (bool, Option<u32>)) -> Vec<Offer> {
    if presets.is_empty() {
        return vec![Offer {
            id: format!("{PREFIX}presets.none"),
            label: "No presets".to_owned(),
            hover: "The setting bursts.presets names the presets this menu offers.".to_owned(),
            off: Some("The setting bursts.presets names none".to_owned()),
            menu: vec!["Presets".to_owned()],
            checked: None,
        }];
    }
    let again = if running { " They are being found: it starts again." } else { "" };
    of_bursts(presets)
        .map(|(name, settings)| Offer {
            id: format!("{PREFIX}preset.{name}"),
            label: name.to_owned(),
            hover: format!("{}.{again}", described(settings)),
            off: entry_refused(settings, channels),
            menu: vec!["Presets".to_owned()],
            checked: Some(settings == now),
        })
        .collect()
}

/// The presets of bursts among `presets`: each name with its settings.
fn of_bursts(presets: &[AnalysisPresetOwned]) -> impl Iterator<Item = (&str, BurstsSettings)> {
    presets.iter().filter_map(|preset| match preset.settings {
        AnalysisSettingsOwned::Bursts(settings) => Some((preset.name.as_str(), settings)),
        _ => None,
    })
}

/// `settings` with the change of entry `id`; `None` for an id of no setting, and for an end of a ratio criterion
/// that is not set.
pub fn changed(settings: BurstsSettings, id: &str, presets: &[AnalysisPresetOwned]) -> Option<BurstsSettings> {
    let (kind, value) = id.strip_prefix(PREFIX)?.split_once('.')?;
    match kind {
        "preset" => of_bursts(presets).find(|(name, _)| *name == value).map(|(_, settings)| settings),
        "ratio-on" => with_ratio_on(settings, value),
        "ratio-off" => with_ratio_off(settings, value),
        "channel" => Some(BurstsSettings { channel: value.parse().ok()?, ..settings }),
        other => with_time(settings, other, value),
    }
}

/// `settings` with the time `kind` ("short", "long" or "gap") at `value` µs; `None` for another kind.
fn with_time(settings: BurstsSettings, kind: &str, value: &str) -> Option<BurstsSettings> {
    let micros = Micros::new(value.parse().ok()?);
    match kind {
        "short" => Some(BurstsSettings { short: micros, ..settings }),
        "long" => Some(BurstsSettings { long: micros, ..settings }),
        "gap" => Some(BurstsSettings { gap: micros, ..settings }),
        _ => None,
    }
}

/// `settings` with its ratio criterion ending under `off`, in tenths of a dB; `None` where it has none.
fn with_ratio_off(settings: BurstsSettings, off: &str) -> Option<BurstsSettings> {
    let ratio = Thresholds { off: Db::new(off.parse().ok()?), ..settings.ratio? };
    Some(BurstsSettings { ratio: Some(ratio), ..settings })
}

/// `settings` with a ratio criterion that starts at `on`, in tenths of a dB, or none for `none`; a new one ends where
/// the default's does, at most where it starts.
fn with_ratio_on(settings: BurstsSettings, on: &str) -> Option<BurstsSettings> {
    if on == "none" {
        return Some(BurstsSettings { ratio: None, ..settings });
    }
    let on = Db::new(on.parse().ok()?);
    let default = BurstsSettings::DEFAULT.ratio.map_or(on, |r| r.off);
    let off = settings.ratio.map_or_else(|| Db::new(default.get().min(on.get())), |r| r.off);
    Some(BurstsSettings { ratio: Some(Thresholds { on, off }), ..settings })
}

/// Why the session refuses `settings` for an input of `channels`; `None` when it takes them.
fn entry_refused(settings: BurstsSettings, channels: Option<u32>) -> Option<String> {
    if let Some(why) = settings.refused() {
        return Some(format!("Refused: {why}"));
    }
    let channels = channels?;
    (settings.channel >= channels).then(|| format!("The series has {channels} channels, from 0: there is no channel {}", settings.channel))
}

/// `values` with `now` among them where it is set, in order: the value that holds is always listed.
pub(crate) fn offered<T: Copy + Ord>(values: &[T], now: Option<T>) -> Vec<T> {
    let mut offered: Vec<T> = values.iter().copied().chain(now).collect();
    offered.sort_unstable();
    offered.dedup();
    offered
}

/// `tenths` of a dB in words: "12 dB", "9.5 dB".
pub(crate) fn db(tenths: i16) -> String {
    let (whole, tenth) = (tenths / 10, (tenths % 10).abs());
    let sign = if tenths < 0 && whole == 0 { "-" } else { "" };
    if tenth == 0 {
        format!("{whole} dB")
    } else {
        format!("{sign}{whole}.{tenth} dB")
    }
}

/// `time` in words: "250 µs", "5 ms", "1.5 s".
pub(crate) fn time(time: Micros<u32>) -> String {
    crate::words::time_words(Nanos::new(u64::from(time.get()) * 1_000))
}

/// What `settings` set, in words.
fn described(settings: BurstsSettings) -> String {
    let criterion = |name: &str, t: Option<Thresholds>| {
        t.map_or_else(
            || format!("no {name} criterion"),
            |t| format!("{name} from {} to {}", db(t.on.get()), db(t.off.get())),
        )
    };
    format!(
        "Channel {}, windows of {} and {}, {}, {}, gaps of {}, bursts of at most {}",
        settings.channel,
        time(settings.short),
        time(settings.long),
        criterion("level", settings.level),
        criterion("ratio", settings.ratio),
        time(settings.gap),
        time(settings.longest),
    )
}

/// The detector's settings for those of the wire, of the result on lane `lane` that reads `span` of its input alone.
fn producer(settings: BurstsSettings, (lane, span): (ResultLane, Option<TickSpan>)) -> sw_producers::bursts::BurstsSettings {
    let hysteresis = |t: Thresholds| Hysteresis { on: t.on, off: t.off };
    sw_producers::bursts::BurstsSettings {
        channel: settings.channel,
        short: settings.short,
        long: settings.long,
        level: settings.level.map(hysteresis),
        ratio: settings.ratio.map(hysteresis),
        gap: settings.gap,
        longest: settings.longest,
        fft: settings.fft.get(),
        instance: lane.0,
        span,
    }
}

/// The wire's settings for those of the detector and the result lane their instance names; `None` for those the wire
/// refuses.
fn wire(settings: sw_producers::bursts::BurstsSettings) -> Option<(ResultLane, BurstsSettings)> {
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
    wire.refused().is_none().then_some((ResultLane(settings.instance), wire))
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

/// A preset of the app's settings that `session.analyses.presets` leaves out, and why.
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
pub fn presets(settings: &sw_settings::BurstsSettings) -> (Vec<AnalysisPresetOwned>, Vec<PresetLeftOut>) {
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
fn preset_of(preset: &sw_settings::BurstsPreset) -> Result<AnalysisPresetOwned, &'static str> {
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
        None => Ok(AnalysisPresetOwned { name, settings: AnalysisSettingsOwned::Bursts(settings) }),
    }
}

#[cfg(test)]
mod offers_tests {
    use super::*;

    /// The settings take the values of "Clicks" for those of a preset they cannot read.
    #[test]
    fn the_preset_clicks_is_what_a_new_lane_starts_with() {
        let (taken, left_out) = presets(&sw_settings::BurstsSettings::default());
        assert_eq!(left_out, []);
        let clicks = taken.iter().find(|preset| preset.name.as_str() == "Clicks").expect("a preset of the defaults");
        assert!(matches!(clicks.settings, AnalysisSettingsOwned::Bursts(settings) if settings == BurstsSettings::DEFAULT));
    }

    /// Bursts of channel 0 of a series of two channels, with `settings`.
    fn info(settings: BurstsSettings) -> BurstsInfo {
        let input = TrackRef {
            run: RunId { record: [1; 16], nonce: 1 },
            track: sw_api_types::TrackId(1),
        };
        BurstsInfo {
            span: None,
            input,
            lane: ResultLane(0),
            settings,
            job: Some(JobId(0)),
            found: Count::new(0),
            output: TrackRef { track: sw_api_types::TrackId(2), ..input },
        }
    }

    #[test]
    fn every_offered_threshold_is_ticked_once_per_menu_and_taken_unless_off() {
        let entries = settings_entries(&info(BurstsSettings::DEFAULT), &[], false, Some(2));
        for menu in ["Ratio on", "Ratio off", "Short window", "Long window", "Min gap", "Channel"] {
            let ticked = entries.iter().filter(|e| e.menu == [menu] && e.checked == Some(true)).count();
            assert_eq!(ticked, 1, "{menu}");
        }
        for entry in entries.iter().filter(|e| e.id.starts_with(PREFIX) && e.id != REMOVE && !e.id.contains("presets")) {
            let next = changed(BurstsSettings::DEFAULT, &entry.id, &[]).expect("a setting");
            assert_eq!(entry_refused(next, Some(2)).is_some(), entry.off.is_some(), "{}", entry.id);
        }
        let off = |id: &str| entries.iter().find(|e| e.id == id).and_then(|e| e.off.clone());
        assert!(off("bursts.ratio-on.60").is_none(), "on at off: taken");
        assert!(off("bursts.long.100000").is_none(), "over the short window");
        let low = BurstsSettings { ratio: Some(Thresholds::db(6, 3)), ..BurstsSettings::DEFAULT };
        let entries = settings_entries(&info(low), &[], false, Some(2));
        let over = entries.iter().find(|e| e.id == "bursts.ratio-off.90").expect("listed");
        assert!(over.off.is_some(), "an end over the start: off");
    }

    #[test]
    fn a_setting_that_holds_off_the_list_is_listed_too() {
        let odd = BurstsSettings { gap: Micros::new(7_500), channel: 3, ..BurstsSettings::DEFAULT };
        let entries = settings_entries(&info(odd), &[], false, Some(2));
        let gap = entries.iter().find(|e| e.id == "bursts.gap.7500").expect("the gap that holds");
        assert_eq!((gap.label.as_str(), gap.checked), ("7.5 ms", Some(true)));
        let channel = entries.iter().find(|e| e.id == "bursts.channel.3").expect("the channel that holds");
        assert!(channel.off.is_some(), "past the series' channels");
    }

    #[test]
    fn a_ratio_criterion_is_dropped_and_set_again() {
        let none = changed(BurstsSettings::DEFAULT, NO_RATIO, &[]).expect("a setting");
        assert_eq!(none.ratio, None);
        assert!(changed(none, "bursts.ratio-off.30", &[]).is_none(), "no criterion to end");
        let again = changed(none, "bursts.ratio-on.30", &[]).expect("a setting");
        assert_eq!(again.ratio, Some(Thresholds::db(3, 3)), "it ends at most where it starts");
    }

    #[test]
    fn levels_and_times_read_in_words() {
        assert_eq!([db(120), db(95), db(-5), db(-760)], ["12 dB", "9.5 dB", "-0.5 dB", "-76 dB"]);
        let times = [250, 5_000, 7_500, 1_500_000].map(|t| time(Micros::new(t)));
        assert_eq!(times, ["250 µs", "5 ms", "7.5 ms", "1.5 s"]);
    }
}
