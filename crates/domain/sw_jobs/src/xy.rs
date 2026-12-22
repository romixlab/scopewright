//! What a series lane offers to draw against another (TL-262): Analyse ▸ XY with ▸ each other series of the same run,
//! which opens the XY view bound to the pair.

use crate::offer::{ANALYSE, Offer};
use eventfull_core::{Element, ItemsOwned, RunId, TrackId, TrackKindOwned};
use eventfull_store::{Described, Store, describe};
use sw_api_types::{SeriesChannel, TrackPair};

/// The kind of the XY view in a layout.
pub const XY_VIEW: &str = "xy-view";
/// The submenu of Analyse that lists the series a lane's series draws against.
pub const XY_WITH: &str = "XY with";
/// What begins the id of an Analyse ▸ XY with entry; the y track's id in hex follows: `analyse.xy/<track>`.
pub const PREFIX: &str = "analyse.xy/";
/// The most channels of one track the submenu lists: those of a stereo sound or a multichannel capture's first 16.
pub const CHANNELS_MAX: u16 = 16;

/// The entries Analyse ▸ XY with of the lane of `track`, a series of real numbers: one per other channel of such a
/// series of its run, by label, the lane's first channel across; one entry, off, where the run holds no other, and
/// one, off, for a lane of another kind.
pub fn analyse_entries(store: &Store, track: TrackId) -> Vec<Offer> {
    let Some(run) = run_of(store, track) else {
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
    let x = SeriesChannel { track, channel: 0 };
    let partners: Vec<(SeriesChannel, String)> = channels(store, run).into_iter().filter(|(y, _)| *y != x).collect();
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
        let off = "The run of this lane holds no other channel of numbers to draw it against.".to_owned();
        return vec![entry(PREFIX.to_owned(), "No other channel".to_owned(), Some(off))];
    }
    let id = |y: SeriesChannel| format!("{PREFIX}{:016x}/{}", y.track.0, y.channel);
    partners.into_iter().map(|(y, label)| entry(id(y), label, None)).collect()
}

/// The pair Analyse ▸ XY with entry `id` of the lane of `track` names: the lane's first channel across, the entry's
/// channel up.
pub fn pair_of(store: &Store, track: TrackId, id: &str) -> Option<TrackPair> {
    let (hex, channel) = id.strip_prefix(PREFIX)?.split_once('/')?;
    let y = SeriesChannel {
        track: TrackId(u64::from_str_radix(hex, 16).ok()?),
        channel: channel.parse().ok()?,
    };
    let run = run_of(store, track)?;
    let x = SeriesChannel { track, channel: 0 };
    channels(store, run).iter().any(|(found, _)| *found == y).then_some(TrackPair { run, x, y })
}

/// The run that holds `track` as a series of real numbers: the first that is put on it or written to it.
fn run_of(store: &Store, track: TrackId) -> Option<RunId> {
    crate::analysis::runs_over(store, track)
        .into_iter()
        .find(|run| channels(store, *run).iter().any(|(found, _)| found.track == track))
}

/// Every channel of the series tracks of `run` whose samples are real numbers, not bits, complex values or a grid, with
/// its label ([channel_label]). A track's first [CHANNELS_MAX] channels at most.
fn channels(store: &Store, run: RunId) -> Vec<(SeriesChannel, String)> {
    let Ok(described) = store.described(run) else { return Vec::new() };
    let real = |items: &ItemsOwned| match items {
        ItemsOwned::Numbers { element, .. } => element.element().is_some_and(|e| e != Element::Bool && e.scalar() == e),
        _ => false,
    };
    let mut out = Vec::new();
    for def in described.tracks.values().filter(|def| real(&def.items)) {
        let TrackKindOwned::Series(series) = &def.kind else { continue };
        if !series.axes.is_empty() {
            continue;
        }
        let track = describe::track_def_id(def);
        let count = u16::try_from(series.channels.0).map_or(CHANNELS_MAX, |count| count.min(CHANNELS_MAX));
        for channel in 0..count {
            let c = SeriesChannel { track, channel };
            out.push((c, channel_label(&described, c).unwrap_or_else(|| def.label.clone())));
        }
    }
    out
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
