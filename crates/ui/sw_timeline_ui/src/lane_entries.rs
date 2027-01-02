//! How a lane's menu draws what `sw_jobs::offers` lists (TL-317): the analyses and operators as tiles with a picture,
//! those for the other kind of lane folded away, and a result's own settings under its name: a slider for sizes and
//! times, a row of choices for the rest. In the selection's menu every entry is a line of text ([plain]).
//!
//! The lane of a recorded input also offers to record it again (REC-20): the entry opens the Record panel at the input
//! and starts nothing.

use crate::hints;
use eventfull_timeline::widget::{
    LaneAction, LaneActionChosen, LaneActionControl, LaneActionGroup, LaneActions, LaneInput, LanePicture, PicturePart,
};
use sw_api_types::{RoleOwned, SourceRefOwned};
use sw_capture::DEVICE_DIMENSION;
use sw_capture::eventfull_store::describe::Described;
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_chart_tracks::ChartKind;
use sw_commands::Commands;
use sw_jobs::{ANALYSE, OPERATORS, Offer};
use ww_api::prelude::MaxLen;

/// The settings of many ordered values, by the submenu that lists them: a slider each. "Window" is a rate's: a
/// spectrogram's window function is a choice of three pictures.
const SLIDERS: [&str; 10] = [
    "FFT size",
    "Ratio on",
    "Ratio off",
    "Short window",
    "Long window",
    "Min gap",
    "Step",
    "Groups",
    "Smallest group",
    "Farthest in a group",
];
/// Charts of a lane's messages (TL-375): two who talk, an arrow there and one back.
const LADDER: LanePicture = LanePicture::new(
    [22, 16],
    &[
        PicturePart::Faint(&[[30, 10], [30, 150]]),
        PicturePart::Faint(&[[190, 10], [190, 150]]),
        PicturePart::Line(&[[30, 35], [190, 60]]),
        PicturePart::Line(&[[190, 100], [30, 125]]),
    ],
);

/// Charts of a signal's timing (TL-375): two traces that cross on both sides of an open eye.
const EYE: LanePicture = LanePicture::new(
    [22, 16],
    &[
        PicturePart::Faint(&[[110, 20], [110, 140]]),
        PicturePart::Line(&[[10, 30], [50, 30], [85, 130], [135, 130], [170, 30], [210, 30]]),
        PicturePart::Line(&[[10, 130], [50, 130], [85, 30], [135, 30], [170, 130], [210, 130]]),
    ],
);

/// An operator of two series (TL-283): two lines that become one.
const JOINED: LanePicture = LanePicture::new(
    [22, 16],
    &[
        PicturePart::Line(&[[20, 30], [110, 30], [150, 80]]),
        PicturePart::Line(&[[20, 130], [110, 130], [150, 80], [210, 80]]),
    ],
);

/// The submenu of the channels a result reads.
const CHANNEL: &str = "Channel";
/// The most channels one row holds as choices; more are a slider.
const CHANNELS_IN_ROW: usize = 6;
/// The submenu of the user's own presets, whose names have any length: a list that unfolds.
const PRESETS: &str = "Presets";
/// The submenu of what bursts are compared by, several at once: a list with ticks.
const COMPARE_BY: &str = "Compare by";

/// The id of the entry that opens the Record panel at a lane's input.
const RECORD_AGAIN: &str = "record.again";
/// The dimension that names the bus a track's items are of.
const BUS_DIMENSION: &str = "bus";
/// The path of a sound card's one stream.
const SOUND_PATH: &str = "samples";

/// The entries of `rest` in a lane's menu, before them "Record again" on the lane of an input the session of `commands`
/// recorded.
pub(crate) fn offered_again(commands: Commands, rest: LaneActions) -> LaneActions {
    Box::new(move |lane| {
        let input = input_of(commands.captures().store(), lane);
        let mut entries: Vec<LaneAction> = input.map(|input| again(&input, lane)).into_iter().collect();
        entries.extend(rest(lane));
        entries
    })
}

/// Follows the entry `chosen` in a lane's menu when it is "Record again": asks the window `ctx` draws for the Record
/// panel at the lane's input. Whether it was that entry.
pub(crate) fn chosen_again(ctx: &egui::Context, commands: &Commands, chosen: &LaneActionChosen) -> bool {
    if chosen.id != RECORD_AGAIN {
        return false;
    }
    match input_of(commands.captures().store(), chosen.track) {
        Some(input) => hints::ask_to_record(ctx, commands.focused(), input),
        None => sw_panels::notice::raise(ctx, "Record did not open", "the lane no longer says which input it is of"),
    }
    true
}

/// The entry that opens the Record panel at `input`, the one `lane` was recorded from.
fn again(input: &SourceRefOwned, lane: LaneTrack) -> LaneAction {
    let (role, path) = (input.role.0.as_str(), input.path.as_str());
    LaneAction {
        id: RECORD_AGAIN.to_owned(),
        label: "Record again".to_owned(),
        hover: format!("Opens the Record panel at {role} {path}. Nothing records until you press Record there"),
        off: lane
            .project
            .map(|_| "The lane is of a compared project: its inputs are recorded in its own window".to_owned()),
        ..LaneAction::default()
    }
}

/// The input `lane` in `store` was recorded from, by its newest run that names one; `None` for an imported file, a result
/// and every other lane of no input.
fn input_of(store: &Store, lane: LaneTrack) -> Option<SourceRefOwned> {
    let runs = lane.run.map_or_else(|| sw_jobs::runs_over(store, lane.track), |run| vec![run]);
    runs.into_iter().rev().find_map(|run| {
        let described = store.described(run).ok()?;
        device_input(&described, lane).or_else(|| sound_input(&described, lane))
    })
}

/// The stream or the bus of a device the track of `lane` holds, as the run `described` says.
fn device_input(described: &Described, lane: LaneTrack) -> Option<SourceRefOwned> {
    let def = described.track_by_id(lane.track)?;
    let named = |name: &str| {
        def.dimensions
            .iter()
            .find(|dimension| dimension.name == name)
            .map(|dimension| dimension.value.as_str())
    };
    // a bus's track goes by the bus, a stream's by its label
    source(named(DEVICE_DIMENSION)?, named(BUS_DIMENSION).unwrap_or(def.label.as_str()))
}

/// The sound card's input the track of `lane` is a take of, as the run `described` says.
fn sound_input(described: &Described, lane: LaneTrack) -> Option<SourceRefOwned> {
    described.track_by_id(lane.track)?;
    let take = sw_sound::TakeName::of(&sw_sound::source_of(described.run.as_ref()?)?)?;
    source(&take.role, SOUND_PATH)
}

/// The source `path` of the device under `role`; `None` for a name longer than any source has.
fn source(role: &str, path: &str) -> Option<SourceRefOwned> {
    Some(SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).ok()?),
        path: MaxLen::new(path.to_owned()).ok()?,
    })
}

/// `offer` as an entry of the selection's menu, in the submenus it names.
pub(crate) fn plain(offer: Offer) -> LaneAction {
    LaneAction {
        recompute: sw_jobs::recompute::is_entry(&offer.id),
        on_empty: sw_jobs::respan::Entry::of(&offer.id).is_some(),
        id: offer.id,
        label: offer.label,
        hover: offer.hover,
        off: offer.off,
        menu: offer.menu,
        checked: offer.checked,
        ..LaneAction::default()
    }
}

/// `offers` as the entries of the menu of a lane that `holds` samples or events.
pub(crate) fn drawn(offers: Vec<Offer>, holds: LaneInput) -> Vec<LaneAction> {
    let channels = offers.iter().filter(|offer| offer.menu.first().is_some_and(|menu| menu == CHANNEL)).count();
    offers.into_iter().map(|offer| entry(offer, (channels, holds))).collect()
}

/// `offer` as an entry of the menu of a lane that `holds` samples or events, whose result reads one of `channels`.
fn entry(offer: Offer, (channels, holds): (usize, LaneInput)) -> LaneAction {
    let opens = [
        sw_jobs::packets::OPEN,
        sw_jobs::packets::ASK,
        sw_jobs::can::SIGNALS,
        sw_jobs::camera::OPEN,
    ];
    if opens.contains(&offer.id.as_str()) {
        return plain(offer);
    }
    let outer = offer.menu.first().map(String::as_str);
    if matches!(outer, Some(ANALYSE | OPERATORS)) {
        let (input, picture) = tile(&offer, holds);
        return LaneAction {
            menu: offer.menu.get(1..).unwrap_or_default().to_vec(),
            control: LaneActionControl::Tile(input),
            picture: Some(picture),
            ..plain(offer)
        };
    }
    let group = title(&offer.id).map_or(LaneActionGroup::Analyse, |title| LaneActionGroup::Computed(title.to_owned()));
    let control = control(&offer, channels);
    let picture = picture(&offer.id);
    let mut entry = LaneAction { group, control, picture, ..plain(offer) };
    if entry.menu.first().is_some_and(|menu| menu == CHANNEL)
        && let Some(number) = entry.label.strip_prefix("Channel ")
    {
        entry.label = number.to_owned();
    }
    entry
}

/// The control of a result's own entry `offer`.
fn control(offer: &Offer, channels: usize) -> LaneActionControl {
    match offer.menu.first().map(String::as_str) {
        None | Some(PRESETS | COMPARE_BY) => LaneActionControl::Text,
        Some(CHANNEL) if channels > CHANNELS_IN_ROW => LaneActionControl::Stops,
        Some(menu) if SLIDERS.contains(&menu) || offer.id.starts_with("rate.window.") => LaneActionControl::Stops,
        Some(_) => LaneActionControl::Choice,
    }
}

/// What the analysis or operator `offer` takes, and its picture. One that takes both takes what the lane `holds`.
fn tile(offer: &Offer, holds: LaneInput) -> (LaneInput, LanePicture) {
    if let Some(kind) = offer.id.strip_prefix(sw_jobs::charts::PREFIX).and_then(ChartKind::named)
        && kind.is_of_timing()
    {
        let input = if kind == ChartKind::Eye { LaneInput::Samples } else { holds };
        return (input, EYE);
    }
    if let Some(picture) = offer.id.strip_prefix(sw_jobs::charts::PREFIX).and_then(ChartKind::named).and_then(of_radio) {
        return (LaneInput::Samples, picture);
    }
    match of_events(&offer.id) {
        Some(picture) => (LaneInput::Events, picture),
        None => (LaneInput::Samples, of_samples(&offer.id)),
    }
}

/// The picture of a chart of a radio signal; `None` for another kind.
const fn of_radio(kind: ChartKind) -> Option<LanePicture> {
    match kind {
        ChartKind::Constellation | ChartKind::Smith => Some(LanePicture::XY),
        ChartKind::SpectralMask | ChartKind::SParameters => Some(LanePicture::SPECTRUM),
        ChartKind::Waterfall => Some(LanePicture::SPECTROGRAM),
        _ => None,
    }
}

/// The picture of the analysis `id` where it reads events.
fn of_events(id: &str) -> Option<LanePicture> {
    match id {
        sw_jobs::rate::RATE => Some(LanePicture::RATE),
        sw_jobs::filter::FILTER => Some(LanePicture::FILTER),
        sw_jobs::heat_map::HEAT_MAP => Some(LanePicture::HEAT),
        sw_jobs::burst_groups::BURST_GROUPS => Some(LanePicture::BURSTS),
        sw_jobs::offers::TABLE => Some(LanePicture::TABLE),
        sw_jobs::offers::HISTOGRAM => Some(LanePicture::HISTOGRAM),
        id if id.starts_with(sw_jobs::charts::PREFIX) => Some(LADDER),
        _ => None,
    }
}

/// The picture of the analysis or operator `id` that reads samples. XY with's entries name the other track in their ids.
fn of_samples(id: &str) -> LanePicture {
    match id {
        #[cfg(not(target_arch = "wasm32"))]
        sw_jobs::spectrogram::SPECTROGRAM => LanePicture::SPECTROGRAM,
        #[cfg(not(target_arch = "wasm32"))]
        sw_jobs::spectrum::SPECTRUM => LanePicture::SPECTRUM,
        sw_jobs::bursts::BURSTS => LanePicture::BURSTS,
        sw_jobs::operator::SPLIT => LanePicture::SPLIT,
        id if id.starts_with(sw_jobs::xy::PREFIX) => LanePicture::XY,
        id if sw_jobs::operator::is_of_two(id) => JOINED,
        _ => LanePicture::FLASK,
    }
}

/// The picture of a result's own entry `id`: a window function's shape, Remove's bin, Compute's arrow.
fn picture(id: &str) -> Option<LanePicture> {
    match id.split_once('.')?.1 {
        "window.rectangular" => Some(LanePicture::WINDOW_RECTANGULAR),
        "window.hann" => Some(LanePicture::WINDOW_HANN),
        "window.blackman-harris" => Some(LanePicture::WINDOW_BLACKMAN_HARRIS),
        "remove" => Some(LanePicture::TRASH),
        "compute" | "recompute" | "span.whole" | "span.selection" => Some(LanePicture::PLAY),
        _ => None,
    }
}

/// The name of the result whose lane holds entry `id`.
fn title(id: &str) -> Option<&'static str> {
    match id.split_once('.')?.0 {
        "spectrogram" => Some("Spectrogram"),
        "bursts" => Some("Bursts"),
        "rate" => Some("Rate"),
        "filter" => Some("Filter"),
        "heat_map" => Some("Heat map"),
        "packets" => Some("Packet lane"),
        "burst_groups" => Some("Groups of bursts"),
        "operator" => Some("Operator"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn offer(id: &str, menu: &[&str], label: &str) -> Offer {
        Offer {
            id: id.to_owned(),
            label: label.to_owned(),
            hover: String::new(),
            off: None,
            menu: menu.iter().map(|&m| m.to_owned()).collect(),
            checked: None,
        }
    }

    fn channels(n: usize) -> Vec<Offer> {
        (1..=n)
            .map(|at| offer(&format!("spectrogram.channel.{}", at - 1), &["Channel"], &format!("Channel {at}")))
            .collect()
    }

    #[test]
    fn record_again_names_its_input_and_is_off_on_a_compared_lane() {
        let input = source("pw0", "plug.current").expect("short");
        let own = LaneTrack::of(sw_api_types::TrackId(1));
        let entry = again(&input, own);
        assert_eq!(
            (entry.id.as_str(), entry.label.as_str(), entry.off.as_deref()),
            (RECORD_AGAIN, "Record again", None)
        );
        assert!(entry.hover.contains("pw0 plug.current"), "{}", entry.hover);

        let compared = LaneTrack { project: Some(sw_api_types::ProjectId([1; 16])), ..own };
        assert!(again(&input, compared).off.is_some_and(|why| why.contains("compared project")));
    }

    fn drawn_on_samples(offers: Vec<Offer>) -> Vec<LaneAction> {
        drawn(offers, LaneInput::Samples)
    }

    #[test]
    fn a_chart_of_edges_takes_samples_and_events_an_eye_samples_alone() {
        let chart = |kind: ChartKind| offer(&format!("{}{}", sw_jobs::charts::PREFIX, kind.name()), &[ANALYSE, "Charts"], kind.title());
        let taken = |kind, holds| drawn(vec![chart(kind)], holds)[0].control;
        for holds in [LaneInput::Samples, LaneInput::Events] {
            assert_eq!(taken(ChartKind::EdgeTiming, holds), LaneActionControl::Tile(holds));
            assert_eq!(taken(ChartKind::Eye, holds), LaneActionControl::Tile(LaneInput::Samples));
            assert_eq!(taken(ChartKind::Waterfall, holds), LaneActionControl::Tile(LaneInput::Samples));
            assert_eq!(taken(ChartKind::MessageLadder, holds), LaneActionControl::Tile(LaneInput::Events));
        }
    }

    #[test]
    fn an_analysis_is_a_tile_for_what_it_takes_and_xy_with_keeps_its_list() {
        let drawn = drawn_on_samples(vec![
            offer(sw_jobs::rate::RATE, &[ANALYSE], "Rate"),
            offer(sw_jobs::operator::SPLIT, &[OPERATORS], "Split channels"),
            offer(&format!("{}1", sw_jobs::xy::PREFIX), &[ANALYSE, "XY with"], "tank.level"),
            offer("operators.product/0000000000000001", &[OPERATORS, "Product with"], "tank.level"),
        ]);
        let tiles: Vec<_> = drawn.iter().map(|e| (e.control, e.menu.clone(), e.picture)).collect();
        assert_eq!(
            tiles,
            [
                (LaneActionControl::Tile(LaneInput::Events), vec![], Some(LanePicture::RATE)),
                (LaneActionControl::Tile(LaneInput::Samples), vec![], Some(LanePicture::SPLIT)),
                (LaneActionControl::Tile(LaneInput::Samples), vec!["XY with".to_owned()], Some(LanePicture::XY)),
                (LaneActionControl::Tile(LaneInput::Samples), vec!["Product with".to_owned()], Some(JOINED)),
            ]
        );
    }

    #[test]
    fn a_rates_window_is_a_slider_and_a_spectrograms_a_choice_of_pictures() {
        let drawn = drawn_on_samples(vec![
            offer("rate.window.1000", &["Window"], "1 s"),
            offer("spectrogram.window.hann", &["Window"], "Hann"),
        ]);
        let [rate, spectrogram] = &drawn[..] else { panic!("both kept") };
        assert_eq!(rate.control, LaneActionControl::Stops);
        assert_eq!(rate.group, LaneActionGroup::Computed("Rate".to_owned()));
        assert_eq!(spectrogram.control, LaneActionControl::Choice);
        assert_eq!(spectrogram.picture, Some(LanePicture::WINDOW_HANN));
    }

    #[test]
    fn what_bursts_are_compared_by_is_a_list_and_the_number_of_groups_a_slider() {
        let drawn = drawn_on_samples(vec![
            offer("burst_groups.by.shape", &["Compare by"], "Shape"),
            offer("burst_groups.groups.2", &["Groups"], "2"),
            offer("burst_groups.decay.two", &["Decay"], "Two where it has them"),
        ]);
        let controls: Vec<_> = drawn.iter().map(|entry| entry.control).collect();
        assert_eq!(controls, [LaneActionControl::Text, LaneActionControl::Stops, LaneActionControl::Choice]);
        assert_eq!(drawn[0].group, LaneActionGroup::Computed("Groups of bursts".to_owned()));
    }

    #[test]
    fn compute_again_is_the_entry_the_stale_lights_card_offers() {
        let drawn = drawn_on_samples(vec![
            offer("rate.compute", &[], "Compute 1 waiting run"),
            offer("rate.recompute", &[], "Compute again"),
        ]);
        let marked: Vec<bool> = drawn.iter().map(|entry| entry.recompute).collect();
        assert_eq!(marked, [false, true], "the card offers the marked one alone");
        assert_eq!(drawn[1].group, LaneActionGroup::Computed("Rate".to_owned()));
    }

    #[test]
    fn channels_are_choices_while_a_row_holds_them() {
        let few = drawn_on_samples(channels(CHANNELS_IN_ROW));
        assert!(few.iter().all(|e| e.control == LaneActionControl::Choice));
        assert_eq!(few[1].label, "2", "the row is named Channel");
        let many = drawn_on_samples(channels(CHANNELS_IN_ROW + 1));
        assert!(many.iter().all(|e| e.control == LaneActionControl::Stops));
    }
}
