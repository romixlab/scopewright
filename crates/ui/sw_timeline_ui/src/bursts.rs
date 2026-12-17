//! The bursts of a series lane from its menu (TL-15). Any series lane's menu offers Analyse ▸ Bursts: the bursts are
//! found in the background and show as an events lane right under the series, a span per burst. That lane's own menu
//! holds the thresholds, each ticked where it holds, the named presets of the app's settings and Remove; a change
//! finds them again.
//!
//! An entry that would give settings the session refuses stays in its menu, off, saying why.

use crate::analyse::{Call, Done};
use eventfull_timeline::widget::LaneAction;
use std::collections::BTreeSet;
use sw_api::sw_session_api::{BurstsInfo, BurstsPresetOwned, BurstsSettings, Db, Thresholds};
use sw_api_types::ww_si::Micros;
use sw_api_types::{TrackId, TrackRef};
use sw_capture::Bursts;
use sw_capture::eventfull_store::Store;
use sw_panels::Api;
use wire_weaver::CallContext;

/// The id of Analyse ▸ Bursts.
pub(crate) const BURSTS: &str = "analyse.bursts";
/// What the ids of a bursts lane's entries start with.
pub(crate) const PREFIX: &str = "bursts.";
/// The id of Remove on a bursts lane.
const REMOVE: &str = "bursts.remove";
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
/// Most channels the menu lists; `session.find_bursts` takes any.
const CHANNELS_MAX: u32 = 64;

/// The series track `track` of a run the store shows; `None` for a track that is no series the bursts read.
pub(crate) fn series_of(store: &Store, track: TrackId) -> Option<TrackRef> {
    let shown = store.snapshot().ok()?;
    let runs: BTreeSet<_> = shown.layers.get(&track)?.iter().map(|layer| layer.run).collect();
    runs.into_iter()
        .find(|run| Bursts::channels_of(store, (*run, track)).is_some())
        .map(|tape| TrackRef { tape, track })
}

/// The entry Analyse ▸ Bursts of a series lane; off when `has` bursts already.
pub(crate) fn analyse_entry(has: bool) -> LaneAction {
    LaneAction {
        id: BURSTS.to_owned(),
        label: "Bursts".to_owned(),
        hover: "Finds the bursts of this series in the background (cracks, clicks, hits), as an events lane right under \
                it: a span per burst, with its peak, rise, energy and centroid. Its thresholds and presets are in that \
                lane's menu."
            .to_owned(),
        off: has.then(|| "It has them: the lane under it. Its menu holds the thresholds, the presets and Remove.".to_owned()),
        menu: vec![crate::analyse::ANALYSE.to_owned()],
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
pub(crate) fn settings_entries(
    bursts: &BurstsInfo,
    presets: &[BurstsPresetOwned],
    running: bool,
    channels: Option<u32>,
) -> Vec<LaneAction> {
    let now = bursts.settings;
    let again = if running {
        "They are being found: a change starts again."
    } else {
        "A change finds them again."
    };
    let choices = ratio_choices(now).into_iter().chain(time_choices(now)).chain(channel_choices(now, channels));
    let mut entries: Vec<LaneAction> = choices
        .map(|choice| LaneAction {
            off: changed(now, &choice.id, presets).map_or_else(
                || Some("No ratio criterion: choose where a burst starts first".to_owned()),
                |next| refused(next, channels),
            ),
            id: choice.id,
            label: choice.label,
            hover: format!("{} {again}", choice.hover),
            menu: vec![choice.menu.to_owned()],
            checked: Some(choice.holds),
        })
        .collect();
    entries.extend(preset_entries(now, presets, (running, channels)));
    entries.push(LaneAction {
        id: REMOVE.to_owned(),
        label: "Remove bursts".to_owned(),
        hover: "Stops finding them and takes their lane off the timeline; Analyse ▸ Bursts on the series finds them again".to_owned(),
        ..LaneAction::default()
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
fn preset_entries(now: BurstsSettings, presets: &[BurstsPresetOwned], (running, channels): (bool, Option<u32>)) -> Vec<LaneAction> {
    if presets.is_empty() {
        return vec![LaneAction {
            id: format!("{PREFIX}presets.none"),
            label: "No presets".to_owned(),
            hover: "The setting bursts.presets names the presets this menu offers.".to_owned(),
            off: Some("The setting bursts.presets names none".to_owned()),
            menu: vec!["Presets".to_owned()],
            checked: None,
        }];
    }
    let again = if running { " They are being found: it starts again." } else { "" };
    presets
        .iter()
        .map(|preset| LaneAction {
            id: format!("{PREFIX}preset.{}", preset.name.as_str()),
            label: preset.name.to_string(),
            hover: format!("{}.{again}", described(preset.settings)),
            off: refused(preset.settings, channels),
            menu: vec!["Presets".to_owned()],
            checked: Some(preset.settings == now),
        })
        .collect()
}

/// The command of entry `id` of the lane of `bursts`, said in words, as a call to send.
pub(crate) fn command(api: Api, bursts: &BurstsInfo, presets: &[BurstsPresetOwned], id: &str) -> Option<(String, Call)> {
    if id == REMOVE {
        let what = "Remove bursts".to_owned();
        return Some((what.clone(), Box::pin(remove(api, bursts.input, what))));
    }
    let settings = changed(bursts.settings, id, presets)?;
    let what = "New bursts settings".to_owned();
    Some((what.clone(), Box::pin(find(api, bursts.input, settings, what))))
}

/// Finds the bursts of series track `input` with the default settings, said in words, as a call to send.
pub(crate) fn begin(api: Api, input: TrackRef) -> (String, Call) {
    let what = "Bursts".to_owned();
    (what.clone(), Box::pin(find(api, input, BurstsSettings::DEFAULT, what)))
}

/// Finds the bursts of `input` with `settings`.
async fn find(api: Api, input: TrackRef, settings: BurstsSettings, what: String) -> Done {
    let result = api.session().find_bursts(&CallContext::local(), input, settings).await;
    Done::Sent { what, result: result.map(drop).map_err(|e| e.to_string()) }
}

/// Drops the bursts of `input`.
async fn remove(api: Api, input: TrackRef, what: String) -> Done {
    let result = api.session().drop_bursts(&CallContext::local(), input).await;
    Done::Sent { what, result: result.map_err(|e| e.to_string()) }
}

/// `settings` with the change of entry `id`; `None` for an id of no setting, and for an end of a ratio criterion
/// that is not set.
fn changed(settings: BurstsSettings, id: &str, presets: &[BurstsPresetOwned]) -> Option<BurstsSettings> {
    let (kind, value) = id.strip_prefix(PREFIX)?.split_once('.')?;
    match kind {
        "preset" => presets.iter().find(|p| p.name.as_str() == value).map(|p| p.settings),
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
fn refused(settings: BurstsSettings, channels: Option<u32>) -> Option<String> {
    if let Some(why) = settings.refused() {
        return Some(format!("Refused: {why}"));
    }
    let channels = channels?;
    (settings.channel >= channels).then(|| format!("The series has {channels} channels, from 0: there is no channel {}", settings.channel))
}

/// `values` with `now` among them where it is set, in order: the value that holds is always listed.
fn offered<T: Copy + Ord>(values: &[T], now: Option<T>) -> Vec<T> {
    let mut offered: Vec<T> = values.iter().copied().chain(now).collect();
    offered.sort_unstable();
    offered.dedup();
    offered
}

/// `tenths` of a dB in words: "12 dB", "9.5 dB".
fn db(tenths: i16) -> String {
    let (whole, tenth) = (tenths / 10, (tenths % 10).abs());
    let sign = if tenths < 0 && whole == 0 { "-" } else { "" };
    if tenth == 0 {
        format!("{whole} dB")
    } else {
        format!("{sign}{whole}.{tenth} dB")
    }
}

/// `time` in words: "250 µs", "5 ms", "1.5 s".
fn time(time: Micros<u32>) -> String {
    let micros = time.get();
    let (unit, scale) = match micros {
        1_000_000.. => ("s", 1_000_000),
        1_000.. => ("ms", 1_000),
        _ => return format!("{micros} µs"),
    };
    let whole = micros / scale;
    let rest = micros % scale;
    if rest == 0 {
        return format!("{whole} {unit}");
    }
    let fraction = format!("{:0width$}", rest, width = if scale == 1_000 { 3 } else { 6 });
    format!("{whole}.{} {unit}", fraction.trim_end_matches('0'))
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

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_session_api::JobId;
    use sw_api_types::RunId;
    use sw_api_types::ww_si::Count;

    /// Bursts of channel 0 of a series of two channels, with `settings`.
    fn info(settings: BurstsSettings) -> BurstsInfo {
        let input = TrackRef { tape: RunId { record: [1; 16], nonce: 1 }, track: TrackId(1) };
        BurstsInfo {
            input,
            settings,
            job: Some(JobId(0)),
            found: Count::new(0),
            output: TrackRef { track: TrackId(2), ..input },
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
            assert_eq!(refused(next, Some(2)).is_some(), entry.off.is_some(), "{}", entry.id);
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
