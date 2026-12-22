//! What a series lane offers to draw against another (TL-262): Analyse ▸ XY with ▸ each other series at the same time
//! on the same clock, of whatever run (TL-307), which opens the XY view bound to the pair.

use crate::analysis::runs_over;
use crate::offer::{ANALYSE, Offer};
use crate::series::{beside, clock_of, most_shown, tracks_of};
use eventfull_core::{RunId, TrackId, TrackKindOwned};
use eventfull_store::{Described, Store, StoreError};
use eventfull_time::TickSpan;
use sw_api_types::{SeriesChannel, TrackPair, TrackRef};
use sw_capture::Captures;
use sw_producers::series::Series;

/// The kind of the XY view in a layout.
pub const XY_VIEW: &str = "xy-view";
/// The submenu of Analyse that lists the series a lane's series draws against.
pub const XY_WITH: &str = "XY with";
/// What begins the id of an Analyse ▸ XY with entry; the y track's id in hex follows: `analyse.xy/<track>`.
pub const PREFIX: &str = "analyse.xy/";
/// The most channels of one track the submenu lists: those of a stereo sound or a multichannel capture's first 16.
pub const CHANNELS_MAX: u16 = 16;

/// The entries Analyse ▸ XY with of the lane of `track`, a series of real numbers: one per other channel of such a
/// series at the same time on the same clock, by label, the lane's first channel across; one entry, off, where there is
/// no other, and one, off, for a lane of another kind.
pub fn analyse_entries(store: &Store, track: TrackId) -> Vec<Offer> {
    let Some(x) = across(store, track) else {
        return vec![Offer {
            id: PREFIX.to_owned(),
            label: XY_WITH.to_owned(),
            hover: String::new(),
            off: Some(
                "Only a series of real numbers draws against another: open this menu on a lane that draws samples as a line.".to_owned(),
            ),
            menu: vec![ANALYSE.to_owned()],
            checked: None,
        }];
    };
    let partners: Vec<_> = tracks_of(store)
        .into_iter()
        .flat_map(|track| channels(store, x, track))
        .filter(|(y, _)| *y != x)
        .collect();
    let entry = |id: String, label: String, off: Option<String>| Offer {
        id,
        label,
        hover: "Opens the XY view: this lane's first channel across, the one named up, a point per sample. The view and \
                the timeline share the cursor and the selection; a click on the path puts the cursor there."
            .to_owned(),
        off,
        menu: vec![ANALYSE.to_owned(), XY_WITH.to_owned()],
        checked: None,
    };
    if partners.is_empty() {
        let off = "No other channel of numbers runs beside this lane on its clock: record or split one to draw it against.".to_owned();
        return vec![entry(PREFIX.to_owned(), "No other channel".to_owned(), Some(off))];
    }
    let id = |y: SeriesChannel| format!("{PREFIX}{:016x}/{}", y.track.0, y.channel);
    let labels: Vec<_> = partners.iter().map(|partner| told_apart(partner, &partners)).collect();
    partners.iter().zip(labels).map(|((y, _), label)| entry(id(*y), label, None)).collect()
}

/// The label of `partner`, told apart from another of `partners` that reads the same: a channel split off a track is
/// labelled as the channel it was, and is a track of its own.
fn told_apart((y, label): &(SeriesChannel, String), partners: &[(SeriesChannel, String)]) -> String {
    let twice = partners.iter().any(|(other, same)| other.track != y.track && same == label);
    let alone = !partners.iter().any(|(other, _)| other.track == y.track && other.channel != y.channel);
    if twice && alone {
        format!("{label} (own track)")
    } else {
        label.clone()
    }
}

/// The pair Analyse ▸ XY with entry `id` of the lane of `track` names: the lane's first channel across, the entry's
/// channel up.
pub fn pair_of(store: &Store, track: TrackId, id: &str) -> Option<TrackPair> {
    let (hex, channel) = id.strip_prefix(PREFIX)?.split_once('/')?;
    let (up, channel) = (TrackId(u64::from_str_radix(hex, 16).ok()?), channel.parse::<u16>().ok()?);
    let x = across(store, track)?;
    let (y, _) = channels(store, x, up).into_iter().find(|(y, _)| y.channel == channel)?;
    Some(TrackPair { x, y })
}

/// `pair` in the runs that draw its two lanes over `span` of the session's clock: the run that draws the most of the
/// span of the channel across, and the one up in that run, or in the run that draws the most of its own lane there on
/// the same clock. `None` where one of the lanes shows no such channel there.
///
/// # Errors
///
/// [StoreError] when the timeline or a run on it does not read.
pub fn pair_over(captures: &Captures, pair: TrackPair, span: TickSpan) -> Result<Option<TrackPair>, StoreError> {
    let store = captures.store();
    let holds = |c: SeriesChannel, run| real(store, (run, c.track)).is_some_and(|series| u32::from(c.channel) < series.channels.get());
    let Some(across) = most_shown(captures, (pair.x.track, span), |run| holds(pair.x, run))? else {
        return Ok(None);
    };
    let clock = |run, track| clock_of(store, TrackRef { run, track });
    let counts = clock(across, pair.x.track);
    let up = if holds(pair.y, across) {
        Some(across)
    } else {
        most_shown(captures, (pair.y.track, span), |run| holds(pair.y, run) && clock(run, pair.y.track) == counts)?
    };
    Ok(up.map(|up| TrackPair {
        x: SeriesChannel { run: across, ..pair.x },
        y: SeriesChannel { run: up, ..pair.y },
    }))
}

/// The first channel of the lane of `track`, over the first run that holds it as a series of real numbers.
fn across(store: &Store, track: TrackId) -> Option<SeriesChannel> {
    let run = runs_over(store, track).into_iter().find(|run| real(store, (*run, track)).is_some())?;
    Some(SeriesChannel { run, track, channel: 0 })
}

/// The channels of series `track` to draw against `x`, with their labels ([channel_label]): those of its run at the
/// time of `x`, the first [CHANNELS_MAX] at most. None for a track of no real numbers, or on another clock.
fn channels(store: &Store, x: SeriesChannel, track: TrackId) -> Vec<(SeriesChannel, String)> {
    let Some(run) = beside(store, TrackRef { run: x.run, track: x.track }, track) else {
        return Vec::new();
    };
    let (Some(series), Ok(described)) = (real(store, (run, track)), store.described(run)) else {
        return Vec::new();
    };
    let count = u16::try_from(series.channels.get()).map_or(CHANNELS_MAX, |count| count.min(CHANNELS_MAX));
    let all = (0..count).map(|channel| SeriesChannel { run, track, channel });
    all.map(|c| (c, channel_label(&described, c).unwrap_or_else(|| series.label.clone()))).collect()
}

/// Series `track`, a run and a track in it, where its samples are real numbers.
fn real(store: &Store, track: (RunId, TrackId)) -> Option<Series> {
    Series::of_numbers(store, track).filter(Series::is_real)
}

/// The label of channel `c` in `described`: its track's, and the channel's number from 1 where the track has more than
/// one; `None` where `described` holds no such track.
pub fn channel_label(described: &Described, c: SeriesChannel) -> Option<String> {
    let def = described.track_by_id(c.track)?;
    Some(match &def.kind {
        TrackKindOwned::Series(series) if series.channels.0 > 1 => format!("{} · channel {}", def.label, c.channel + 1),
        _ => def.label.clone(),
    })
}
