//! `capture.find` (AI-35): the tracks, the time and the items a person means, by what is selected, a link or a name.

use crate::links::{Led, LinkHost, LinkedSession, led};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use sw_api_types::{ItemRef, LookupError, SELECTION_MAX, SourceRefOwned, TimeRange, TrackRef};
use sw_capture::Tick;
use sw_capture_api::{FOUND_ITEMS_MAX, FOUND_TRACKS_MAX, FoundOwned, ItemPlace, SoughtOwned, TrackInfoOwned};
use sw_reader::PlacedItem;
use sw_session_host::calls::invalid;
use sw_track_reads::{Held, Opened, Reply, TrackHost, find, marks, time, unknown, unread};
use sw_view_api::LinkId;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// What is meant, before it is looked up.
#[derive(Default)]
struct Meant {
    tracks: Vec<TrackRef>,
    /// Its time; `None` for that of the items.
    range: Option<TimeRange>,
    items: Vec<ItemRef>,
    /// More was meant than it holds.
    cut: bool,
}

/// What `sought` means in `session`.
pub fn found<H: LinkHost>(host: &H, session: &Arc<H::Session>, sought: &SoughtOwned) -> Reply<FoundOwned> {
    match sought {
        SoughtOwned::Selected => {
            let selection = session.view().get().selection.clone();
            let (tracks, items) = (selection.tracks.into_inner(), selection.items.into_inner());
            meant(&**session, Meant { tracks, range: selection.range, items, cut: false })
        }
        SoughtOwned::Link(link) => match led(host, session, LinkId(*link)).map_err(unknown)? {
            Led::Source(source) => listed(&**session, |info| is_of(&source, info)),
            Led::Items { first, count } => {
                let (items, cut) = in_a_row(first, count);
                let found = meant(&**session, Meant { items, cut, ..Meant::default() })?;
                if found.items.is_empty() {
                    return Err(unknown(LookupError::UnknownItem));
                }
                Ok(found)
            }
            Led::Place { range, tracks, items } => meant(&**session, Meant { tracks, range: Some(range), items, cut: false }),
        },
        SoughtOwned::Named(text) => {
            let words: Vec<String> = text.split_whitespace().map(str::to_lowercase).collect();
            if words.is_empty() {
                return Err(invalid(0, "a name is not blank"));
            }
            listed(&**session, |info| has_words(info, &words))
        }
        SoughtOwned::Unknown(_) => Err(invalid(0, "a way to find of a later version")),
    }
}

/// The first of `count` items from `first`, and the last where there are more than are looked up; whether some are left
/// out.
fn in_a_row(first: ItemRef, count: Count<Item, u32>) -> (Vec<ItemRef>, bool) {
    let nth = |nth: u32| ItemRef { ordinal: first.ordinal.saturating_add(u64::from(nth)), ..first };
    let listed = count.get().min(SELECTION_MAX as u32);
    let mut items: Vec<ItemRef> = (0..listed).map(nth).collect();
    let is_cut = count.get() > listed;
    if is_cut {
        items.extend(count.get().checked_sub(1).map(nth));
    }
    (items, is_cut)
}

/// Whether the track is of `source`, or of any stream of its device when it names no path.
fn is_of(source: &SourceRefOwned, info: &TrackInfoOwned) -> bool {
    let of = info.source.as_ref();
    of.is_some_and(|of| of.role == source.role && (source.path.is_empty() || of.path == source.path))
}

/// Whether the name, file, role and path of the track hold each of `words`, which are in lower case.
fn has_words(info: &TrackInfoOwned, words: &[String]) -> bool {
    let mut text = info.name.to_lowercase();
    if let Some(file) = &info.file {
        text = format!("{text} {}", file.to_lowercase());
    }
    if let Some(source) = &info.source {
        text = format!("{text} {} {}", source.role.0.as_str(), source.path.as_str()).to_lowercase();
    }
    words.iter().all(|word| text.contains(word.as_str()))
}

/// The tracks of `session` that pass `wanted`, no time and no item of them.
fn listed(session: &impl TrackHost, wanted: impl Fn(&TrackInfoOwned) -> bool) -> Reply<FoundOwned> {
    let mut held = Held::of(session)?;
    let mut tracks = Vec::new();
    for mut run in held.runs_from(None)? {
        match held.tracks(&mut run, session.describers()) {
            Ok(found) => tracks.extend(found.into_iter().map(|found| found.info).filter(&wanted)),
            // the other runs are still searched, as `tracks` lists them
            Err(error) => marks::not_read(&error),
        }
        if tracks.len() > FOUND_TRACKS_MAX {
            break;
        }
    }
    Ok(answer(tracks, None, (Vec::new(), false)))
}

/// Looks up what is `meant`: what is not there any more is left out, and the answer says so.
fn meant(session: &impl TrackHost, meant: Meant) -> Reply<FoundOwned> {
    let mut held = Held::of(session)?;
    let mut by_track: HashMap<TrackRef, Vec<ItemRef>> = HashMap::new();
    for item in meant.items {
        let track = TrackRef { run: held.home(item.run), track: item.track };
        by_track.entry(track).or_default().push(item);
    }
    let mut wanted: Vec<TrackRef> = Vec::new();
    for track in meant.tracks.into_iter().chain(by_track.keys().copied()) {
        if !wanted.contains(&track) {
            wanted.push(track);
        }
    }
    let tracks = told(session, &mut held, &wanted)?;
    let mut is_cut = meant.cut || tracks.len() < wanted.len();
    let mut placed = Vec::new();
    for info in &tracks {
        let Some(items) = by_track.get(&info.track) else { continue };
        let of_track = places(session, info.track, items)?;
        is_cut |= of_track.len() < items.len();
        placed.extend(of_track.into_iter().map(|item| (info.track, item)));
    }
    let range = meant.range.or_else(|| spanned(&placed));
    let places = placed
        .into_iter()
        .map(|(track, item)| ItemPlace { track, at: time(item.start), nth: Index::new(item.nth) });
    Ok(answer(tracks, range, (places.collect(), is_cut)))
}

/// Those of the tracks `wanted` that `held` has, in the order they are wanted.
fn told(session: &impl TrackHost, held: &mut Held, wanted: &[TrackRef]) -> Reply<Vec<TrackInfoOwned>> {
    let runs: BTreeSet<_> = wanted.iter().map(|track| track.run).collect();
    let mut infos: HashMap<TrackRef, TrackInfoOwned> = HashMap::new();
    for mut run in held.runs_from(None)?.into_iter().filter(|run| runs.contains(&run.id)) {
        let found = held.tracks(&mut run, session.describers()).map_err(|error| unread(&error))?;
        infos.extend(found.into_iter().map(|found| (found.info.track, found.info)));
    }
    Ok(wanted.iter().filter_map(|track| infos.remove(track)).collect())
}

/// The items of `track` that are there, in order of time.
fn places(session: &impl TrackHost, track: TrackRef, items: &[ItemRef]) -> Reply<Vec<PlacedItem>> {
    let placed = find(session, track)?;
    let opened = Opened::new(&placed)?;
    let found: Result<Vec<_>, _> = items.iter().filter_map(|item| opened.reader.named(*item).transpose()).collect();
    let mut found = found.map_err(|error| unread(&error))?;
    found.sort_by_key(|item| (item.start, item.nth));
    Ok(found)
}

/// The time from the first of `items` to the end of the last, an instant at the end within it; `None` without items.
fn spanned(items: &[(TrackRef, PlacedItem)]) -> Option<TimeRange> {
    let start = items.iter().map(|(_, item)| item.start).min()?;
    let end = items.iter().map(|(_, item)| item.end.max(Tick(item.start.0.saturating_add(1)))).max()?;
    TimeRange::new(time(start), time(end)).ok()
}

/// The answer, cut to what it holds at most.
fn answer(mut tracks: Vec<TrackInfoOwned>, range: Option<TimeRange>, (mut items, is_cut): (Vec<ItemPlace>, bool)) -> FoundOwned {
    let cut = is_cut || tracks.len() > FOUND_TRACKS_MAX || items.len() > FOUND_ITEMS_MAX;
    tracks.truncate(FOUND_TRACKS_MAX);
    items.truncate(FOUND_ITEMS_MAX);
    FoundOwned {
        tracks: MaxLen::new(tracks).expect("cut to FOUND_TRACKS_MAX"),
        range,
        items: MaxLen::new(items).expect("cut to FOUND_ITEMS_MAX"),
        cut,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{RunId, TrackId};

    #[test]
    fn a_long_row_keeps_its_first_items_and_its_last() {
        let first = ItemRef {
            run: RunId { record: [1; 16], nonce: 1 },
            track: TrackId(1),
            ordinal: 10,
        };
        let ordinals = |count| {
            let (items, is_cut) = in_a_row(first, Count::new(count));
            (items.len(), items.last().map(|item| item.ordinal), is_cut)
        };
        let most = SELECTION_MAX as u32;
        assert_eq!(ordinals(1), (1, Some(10), false));
        assert_eq!(ordinals(most), (SELECTION_MAX, Some(9 + u64::from(most)), false));
        assert_eq!(ordinals(most + 5), (SELECTION_MAX + 1, Some(14 + u64::from(most)), true));
    }
}
