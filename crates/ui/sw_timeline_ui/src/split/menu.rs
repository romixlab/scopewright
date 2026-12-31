//! Which lanes a track splits into, in the menu of the lane of its items and of each of its graphs (TL-381).

use super::{SplitTrack, Tracked, tracked};
use crate::analysis_calls::{Call, Done};
use eventfull_timeline::widget::{LaneAction, LaneActionChosen, LaneActions};
use sw_api::Caller;
use sw_api::sw_session_api::{SplitChoiceOwned, Splits as _, TrackSplitInfoOwned};
use sw_api_types::TrackId;
use sw_commands::Commands;
use sw_lane_split::{Choice, Split};
use ww_api::prelude::MaxLen;

/// The submenu of a lane's menu that holds them.
const SPLIT: &str = "Split into lanes";
/// The submenu in it with the parts that have no lane.
const CARD_ONLY: &str = "In the card only";
/// What the id of each entry starts with: the track follows, then what is asked for.
const PREFIX: &str = "split.";
/// Asks for every lane.
const ALL: &str = "all";
/// Asks for the lane of the items alone.
const ITEMS: &str = "items";
/// Asks for the lane of a part to show or to hide; its path follows.
const PART: &str = "part.";
/// The id of an entry that is never chosen.
const NONE: &str = "split-none";

/// What an entry asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Asked {
    All,
    Items,
    /// The other way round for the part at this path.
    Turn(String),
}

/// `rest` in the menu of a lane, and after them which parts of its items have a lane, for the tracks `known` to split.
pub(super) fn offered_on_lane(known: Tracked, commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let mut entries = rest(lane);
        let split = tracked(&known).iter().find(|split| split.shows_in(lane)).cloned();
        if let Some(split) = split {
            entries.extend(offered(&split));
        } else {
            let holds_items = sw_chart_tracks::holds_items(commands.captures().store(), lane.track);
            entries.push(off(match (lane.project, holds_items) {
                (Some(_), _) => "The lane is of a compared project: its own window splits it",
                (None, Some(true)) => "Its items have no enum, option, number or array to split off, or a look or a decoder shows them",
                (None, _) => "The lane holds samples: only items split",
            }));
        }
        entries
    })
}

/// The entry of a lane that does not split, and `why`.
fn off(why: &str) -> LaneAction {
    LaneAction {
        id: NONE.to_owned(),
        label: SPLIT.to_owned(),
        hover: "Shows each part of the items in a lane of its own".to_owned(),
        off: Some(why.to_owned()),
        ..LaneAction::default()
    }
}

fn offered(split: &SplitTrack) -> Vec<LaneAction> {
    entries(split.lane.track, &split.source.split, &split.chosen())
}

/// The entries for `track`, split as `split`, of which the lanes `chosen` show.
fn entries(track: TrackId, split: &Split, chosen: &Choice) -> Vec<LaneAction> {
    let entry = |asked: String, label: &str, hover: String, checked: bool| LaneAction {
        id: format!("{PREFIX}{:016x}.{asked}", track.0),
        label: label.to_owned(),
        hover,
        menu: vec![SPLIT.to_owned()],
        checked: Some(checked),
        ..LaneAction::default()
    };
    let mut entries = vec![
        entry(ALL.to_owned(), "All", "Shows a lane for each part of the items".to_owned(), *chosen == Choice::All),
        entry(
            ITEMS.to_owned(),
            "None, the items alone",
            "Hides the lane of every part".to_owned(),
            *chosen == Choice::Items,
        ),
    ];
    entries.extend(split.parts.iter().map(|part| {
        let shows = match chosen {
            Choice::All => true,
            Choice::Only(paths) => paths.contains(&part.path),
            Choice::Items => false,
        };
        let about = if part.about.is_empty() {
            String::new()
        } else {
            format!("{}. ", part.about.trim_end_matches('.'))
        };
        let label = if part.path.is_empty() { "The value" } else { &part.path };
        entry(format!("{PART}{}", part.path), label, format!("{about}A click shows or hides its lane"), shows)
    }));
    entries.extend(split.left_out.iter().map(|left| LaneAction {
        id: NONE.to_owned(),
        label: left.path.clone(),
        hover: "Shows in the card over an item".to_owned(),
        off: Some(format!("{} {}", left.path, left.why.words())),
        menu: vec![SPLIT.to_owned(), CARD_ONLY.to_owned()],
        ..LaneAction::default()
    }));
    entries
}

/// The track the entry `id` is of and what it asks for; `None` for an entry of another submenu.
fn read_id(id: &str) -> Option<(TrackId, Asked)> {
    let (track, asked) = id.strip_prefix(PREFIX)?.split_once('.')?;
    let track = TrackId(u64::from_str_radix(track, 16).ok()?);
    let asked = match asked {
        ALL => Asked::All,
        ITEMS => Asked::Items,
        part => Asked::Turn(part.strip_prefix(PART)?.to_owned()),
    };
    Some((track, asked))
}

/// The command of the entry `chosen`, said in words, as a call to send; `None` for an entry of another submenu.
pub(crate) fn command(api: Caller, chosen: &LaneActionChosen) -> Option<(String, Call)> {
    let (track, asked) = read_id(&chosen.id)?;
    let what = SPLIT.to_owned();
    Some((what.clone(), Box::pin(sent(api, track, asked, what))))
}

async fn sent(api: Caller, track: TrackId, asked: Asked, what: String) -> Done {
    let result = choose(&api, track, asked).await;
    Done::Sent { what, result }
}

async fn choose(api: &Caller, track: TrackId, asked: Asked) -> Result<(), String> {
    let (cx, session) = (api.cx(), api.session());
    let choice = match asked {
        Asked::All => SplitChoiceOwned::All,
        Asked::Items => SplitChoiceOwned::Items,
        Asked::Turn(path) => {
            let split = session.splits().read(&cx, track).await.map_err(|error| error.to_string())?;
            turned(&split, &path)
        }
    };
    session.splits().choose(&cx, track, choice).await.map_err(|error| error.to_string())
}

/// The lanes of `split` that show, with that of the part at `path` the other way round.
fn turned(split: &TrackSplitInfoOwned, path: &str) -> SplitChoiceOwned {
    let shows = split.parts.iter().filter(|part| part.shows != (part.path.as_str() == path));
    let paths: Vec<_> = shows.map(|part| part.path.clone()).collect();
    if paths.is_empty() {
        SplitChoiceOwned::Items
    } else if paths.len() == split.parts.len() {
        SplitChoiceOwned::All
    } else {
        SplitChoiceOwned::Only { paths: MaxLen::new(paths).expect("no more than the parts") }
    }
}

#[cfg(test)]
mod tests {
    use super::{Asked, entries, read_id, turned};
    use eventfull_view::decode::GraphFields;
    use sw_api::sw_session_api::{SplitChoiceOwned, SplitKind, SplitPartInfoOwned, TrackSplitInfoOwned};
    use sw_api_types::TrackId;
    use sw_lane_split::{Choice, Split};
    use sw_own_types_testkit::{api, status_type};
    use ww_api::prelude::MaxLen;

    const TRACK: TrackId = TrackId(0xAB);

    #[test]
    fn each_part_is_ticked_while_its_lane_shows_and_names_itself_in_its_id() {
        let split = Split::of(api(), &status_type(), &GraphFields::default());
        let chosen = Choice::Only(["drive.Speed.rpm".to_owned()].into());
        let entries = entries(TRACK, &split, &chosen);
        let ticked: Vec<_> = entries.iter().filter(|entry| entry.checked == Some(true)).collect();
        assert_eq!(ticked.iter().map(|entry| entry.label.as_str()).collect::<Vec<_>>(), ["drive.Speed.rpm"]);
        assert_eq!(read_id(&ticked[0].id), Some((TRACK, Asked::Turn("drive.Speed.rpm".to_owned()))));
        assert_eq!(read_id(&entries[0].id), Some((TRACK, Asked::All)));
        assert_eq!(read_id(&entries[1].id), Some((TRACK, Asked::Items)));
    }

    #[test]
    fn a_part_without_a_lane_says_why_and_is_no_command() {
        let split = Split::of(api(), &status_type(), &GraphFields::default());
        let entries = entries(TRACK, &split, &Choice::All);
        let off: Vec<_> = entries.iter().filter(|entry| entry.off.is_some()).collect();
        assert_eq!(off.len(), split.left_out.len());
        assert!(!off.is_empty(), "the made type has a list");
        assert!(off.iter().all(|entry| read_id(&entry.id).is_none() && entry.menu.len() == 2), "{off:?}");
        for id in ["look.plain", "split.", "split.x.all", "split.ab.part", ""] {
            assert_eq!(read_id(id), None, "{id}");
        }
    }

    #[test]
    fn a_part_turned_joins_or_leaves_the_lanes_that_show() {
        let part = |path: &str, shows| SplitPartInfoOwned {
            path: MaxLen::new(path.to_owned()).expect("short"),
            about: MaxLen::new(String::new()).expect("short"),
            unit: MaxLen::new(String::new()).expect("short"),
            kind: SplitKind::State,
            shows,
        };
        let split = |a, b| TrackSplitInfoOwned {
            parts: MaxLen::new(vec![part("a", a), part("b", b)]).expect("short"),
            left_out: MaxLen::new(Vec::new()).expect("short"),
        };
        let only = |path: &str| SplitChoiceOwned::Only {
            paths: MaxLen::new(vec![MaxLen::new(path.to_owned()).expect("short")]).expect("short"),
        };
        assert_eq!(turned(&split(true, true), "a"), only("b"));
        assert_eq!(turned(&split(true, false), "b"), SplitChoiceOwned::All);
        assert_eq!(turned(&split(true, false), "a"), SplitChoiceOwned::Items);
        assert_eq!(turned(&split(false, false), "a"), only("a"));
    }
}
