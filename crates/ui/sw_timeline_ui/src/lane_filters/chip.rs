//! The filter on a lane's head (TL-380): that there is one, how much matches, and the cross that takes it off. It is as wide with
//! every count, so nothing on the head moves as they grow.

use super::Lane;
use super::entries::{EDIT, OFF};
use egui::{Button, RichText, Role, Ui, WidgetInfo, vec2};
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Item;
use sw_lane_filter::Counts;
use ve_theme::icons::ph;
use ve_theme::{Tip, Tokens};

/// The width of the count, in points: it holds the longest [brief] text, and with the cross it fits the line under the name on
/// a head as wide as it is at first, two groups in. A wider one gets no place there and is not drawn.
const CHIP_WIDTH_PT: f32 = 60.0;
/// The room between the count and the cross, in points.
const GAP_PT: f32 = 2.0;
/// The room between a text and the edge of its button, in points.
const PAD: egui::Vec2 = egui::vec2(2.0, 0.0);

/// Draws the filter of `lane` in `ui`, a right-to-left row; the entry of the lane's menu that a click stands for.
pub(super) fn show(lane: &Lane, ui: &mut Ui) -> Option<&'static str> {
    let kept = std::mem::replace(&mut ui.spacing_mut().button_padding, PAD);
    let apart = std::mem::replace(&mut ui.spacing_mut().item_spacing.x, GAP_PT);
    let off = ui.add(Button::new(RichText::new(ph::X).small()));
    off.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Take the filter off"));
    let off = Tip::new("Take the filter off")
        .text("Shows the whole lane as it is again. Undo brings the filter back.")
        .show(off);
    let icon = if lane.state.is_slow { ph::HOURGLASS } else { ph::FUNNEL };
    let text = RichText::new(format!("{icon} {}", brief(lane))).small();
    let text = if is_wrong(lane) {
        text.color(Tokens::of_ui(ui).colors.warn)
    } else {
        text
    };
    let size = vec2(CHIP_WIDTH_PT, ui.available_height().min(ui.spacing().interact_size.y));
    let count = ui.add_sized(size, Button::new(text).truncate());
    let mode = if lane.state.is_slow { "Slower filter" } else { "Filter" };
    let label = format!("{mode}: {}", short(lane));
    count.widget_info(|| WidgetInfo::labeled(Role::Button, true, label.as_str()));
    let count = Tip::new("Filter of the lane").text(told(lane)).show(count);
    ui.spacing_mut().button_padding = kept;
    ui.spacing_mut().item_spacing.x = apart;
    if off.clicked() {
        return Some(OFF);
    }
    count.clicked().then_some(EDIT)
}

fn is_wrong(lane: &Lane) -> bool {
    lane.is_refused || lane.state.fault.is_some()
}

/// What the chip shows: [short] in at most seven letters, a count that still grows with a plus.
fn brief(lane: &Lane) -> String {
    if is_wrong(lane) {
        return "refused".to_owned();
    }
    let Some(result) = &lane.state.result else {
        return "judging".to_owned();
    };
    let more = if result.counts.is_final() { "" } else { "+" };
    format!("{}{more}", compact(result.counts.matches()))
}

/// What the chip says to a screen reader.
fn short(lane: &Lane) -> String {
    if is_wrong(lane) {
        return "not shown".to_owned();
    }
    let Some(result) = &lane.state.result else {
        return "judging".to_owned();
    };
    let kind = if matches!(result.counts, Counts::Stretches { .. }) {
        " parts"
    } else {
        ""
    };
    let so_far = if result.counts.is_final() { "" } else { " so far" };
    format!("{}{kind}{so_far}", compact(result.counts.matches()))
}

/// `matches` in at most five letters: 99999, 100k, 12M.
fn compact(matches: Count<Item, u64>) -> String {
    match matches.get() {
        n @ 0..100_000 => n.to_string(),
        n @ 100_000..10_000_000 => format!("{}k", n / 1_000),
        n @ 10_000_000..10_000_000_000 => format!("{}M", n / 1_000_000),
        n => format!("{}G", n / 1_000_000_000),
    }
}

/// What the tooltip says.
fn told(lane: &Lane) -> String {
    let text = &lane.state.text;
    if let Some(fault) = &lane.state.fault {
        return format!("{text}\nThe lane shows as without a filter: {fault}. A click edits it.");
    }
    if lane.is_refused {
        return format!("{text}\nThe lane shows as without a filter: the way it is drawn now takes none. A click edits it.");
    }
    let Some(result) = &lane.state.result else {
        return format!("{text}\nNothing is judged yet. A click edits it.");
    };
    let count = match result.counts {
        Counts::Items { matches, judged, unread, is_final } => {
            let far = if is_final { "" } else { " so far, the rest is being judged" };
            let unread = match unread.get() {
                0 => String::new(),
                unread => format!(" {unread} items do not read or suit the filter, and never match."),
            };
            format!("{} of {} items match{far}.{unread}", matches.get(), judged.get())
        }
        Counts::Stretches { matches, judged, is_final } => {
            let far = if is_final { "" } else { " so far, the rest is being judged" };
            format!("{} stretches match in {judged:#} judged{far}.", matches.get())
        }
    };
    let slow = if lane.state.is_slow {
        "\nSlower: a part of it is no plain comparison of one field and runs as a script, for the items the rest does not settle."
    } else {
        ""
    };
    format!("{text}\n{count}{slow}\nA click edits it.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sw_api_types::TrackId;
    use sw_lane_filter::LaneState;

    #[test]
    fn a_count_never_grows_past_five_letters() {
        let told = [0, 99_999, 100_000, 9_999_999, 10_000_000, 9_999_999_999, 12_000_000_000].map(|n| compact(Count::new(n)));
        assert_eq!(told, ["0", "99999", "100k", "9999k", "10M", "9999M", "12G"]);
    }

    #[test]
    fn a_filter_that_judges_nothing_says_why() {
        let mut lane = Lane {
            track: TrackId(1),
            state: LaneState {
                text: "Speed > 3".into(),
                result: None,
                is_slow: false,
                fault: None,
            },
            is_refused: false,
        };
        assert_eq!(short(&lane), "judging");
        lane.state.fault = Some(Arc::from("no field is named Speed"));
        assert_eq!((short(&lane), brief(&lane)), ("not shown".to_owned(), "refused".to_owned()));
        assert!(told(&lane).contains("no field is named Speed"), "{}", told(&lane));
    }
}
