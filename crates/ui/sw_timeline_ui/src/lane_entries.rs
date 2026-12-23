//! How a lane's menu draws what `sw_jobs::offers` lists (TL-317): the analyses and operators as tiles with a picture,
//! those for the other kind of lane folded away, and a result's own settings under its name: a slider for sizes and
//! times, a row of choices for the rest. In the selection's menu every entry is a line of text ([plain]).

use eventfull_timeline::widget::{LaneAction, LaneActionControl, LaneActionGroup, LaneInput, LanePicture};
use sw_jobs::{ANALYSE, OPERATORS, Offer};

/// The settings of many ordered values, by the submenu that lists them: a slider each. "Window" is a rate's: a
/// spectrogram's window function is a choice of three pictures.
const SLIDERS: [&str; 7] = [
    "FFT size",
    "Ratio on",
    "Ratio off",
    "Short window",
    "Long window",
    "Min gap",
    "Step",
];
/// The submenu of the channels a result reads.
const CHANNEL: &str = "Channel";
/// The most channels one row holds as choices; more are a slider.
const CHANNELS_IN_ROW: usize = 6;
/// The submenu of the user's own presets, whose names have any length: a list that unfolds.
const PRESETS: &str = "Presets";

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

/// `offers` as the entries of a lane's menu.
pub(crate) fn drawn(offers: Vec<Offer>) -> Vec<LaneAction> {
    let channels = offers.iter().filter(|offer| offer.menu.first().is_some_and(|menu| menu == CHANNEL)).count();
    offers.into_iter().map(|offer| entry(offer, channels)).collect()
}

/// `offer` as an entry of a lane's menu whose result reads one of `channels`.
fn entry(offer: Offer, channels: usize) -> LaneAction {
    let outer = offer.menu.first().map(String::as_str);
    if matches!(outer, Some(ANALYSE | OPERATORS)) {
        let (input, picture) = tile(&offer);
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
        None | Some(PRESETS) => LaneActionControl::Text,
        Some(CHANNEL) if channels > CHANNELS_IN_ROW => LaneActionControl::Stops,
        Some(menu) if SLIDERS.contains(&menu) || offer.id.starts_with("rate.window.") => LaneActionControl::Stops,
        Some(_) => LaneActionControl::Choice,
    }
}

/// What the analysis or operator `offer` takes, and its picture.
fn tile(offer: &Offer) -> (LaneInput, LanePicture) {
    match of_events(&offer.id) {
        Some(picture) => (LaneInput::Events, picture),
        None => (LaneInput::Samples, of_samples(&offer.id)),
    }
}

/// The picture of the analysis `id` where it reads events.
fn of_events(id: &str) -> Option<LanePicture> {
    match id {
        sw_jobs::rate::RATE => Some(LanePicture::RATE),
        sw_jobs::filter::FILTER => Some(LanePicture::FILTER),
        sw_jobs::heat_map::HEAT_MAP => Some(LanePicture::HEAT),
        sw_jobs::offers::TABLE => Some(LanePicture::TABLE),
        sw_jobs::offers::HISTOGRAM => Some(LanePicture::HISTOGRAM),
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
        "operator" => Some("Split channel"),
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
    fn an_analysis_is_a_tile_for_what_it_takes_and_xy_with_keeps_its_list() {
        let drawn = drawn(vec![
            offer(sw_jobs::rate::RATE, &[ANALYSE], "Rate"),
            offer(sw_jobs::operator::SPLIT, &[OPERATORS], "Split channels"),
            offer(&format!("{}1", sw_jobs::xy::PREFIX), &[ANALYSE, "XY with"], "tank.level"),
        ]);
        let tiles: Vec<_> = drawn.iter().map(|e| (e.control, e.menu.clone(), e.picture)).collect();
        assert_eq!(
            tiles,
            [
                (LaneActionControl::Tile(LaneInput::Events), vec![], Some(LanePicture::RATE)),
                (LaneActionControl::Tile(LaneInput::Samples), vec![], Some(LanePicture::SPLIT)),
                (LaneActionControl::Tile(LaneInput::Samples), vec!["XY with".to_owned()], Some(LanePicture::XY)),
            ]
        );
    }

    #[test]
    fn a_rates_window_is_a_slider_and_a_spectrograms_a_choice_of_pictures() {
        let drawn = drawn(vec![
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
    fn compute_again_is_the_entry_the_stale_lights_card_offers() {
        let drawn = drawn(vec![
            offer("rate.compute", &[], "Compute 1 waiting run"),
            offer("rate.recompute", &[], "Compute again"),
        ]);
        let marked: Vec<bool> = drawn.iter().map(|entry| entry.recompute).collect();
        assert_eq!(marked, [false, true], "the card offers the marked one alone");
        assert_eq!(drawn[1].group, LaneActionGroup::Computed("Rate".to_owned()));
    }

    #[test]
    fn channels_are_choices_while_a_row_holds_them() {
        let few = drawn(channels(CHANNELS_IN_ROW));
        assert!(few.iter().all(|e| e.control == LaneActionControl::Choice));
        assert_eq!(few[1].label, "2", "the row is named Channel");
        let many = drawn(channels(CHANNELS_IN_ROW + 1));
        assert!(many.iter().all(|e| e.control == LaneActionControl::Stops));
    }
}
