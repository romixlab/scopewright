//! The keep rule on a lane's head (REC-27): that there is one, and how it stands. It is as wide in every state, so nothing on the head
//! moves.

use super::form::{brief, bytes};
use egui::{Button, RichText, Role, Ui, WidgetInfo, vec2};
use sw_api::sw_session_api::{KeepDisk, KeepHeldOwned, KeepRuleInfoOwned, KeepWorks};
use ve_theme::icons::ph;
use ve_theme::{Tip, Tokens};

/// The width of the sign, in points: it holds the longest [word].
const SIGN_WIDTH_PT: f32 = 56.0;
/// The room between the text and the edge of the button, in points.
const PAD: egui::Vec2 = egui::vec2(2.0, 0.0);

/// Draws the sign of `info` in `ui`, a right-to-left row; whether it was clicked.
pub(super) fn show(info: &KeepRuleInfoOwned, ui: &mut Ui) -> bool {
    let kept = std::mem::replace(&mut ui.spacing_mut().button_padding, PAD);
    let text = RichText::new(format!("{} {}", ph::CLOCK, word(info))).small();
    let text = if is_wrong(info) {
        text.color(Tokens::of_ui(ui).colors.warn)
    } else {
        text
    };
    let size = vec2(SIGN_WIDTH_PT, ui.available_height().min(ui.spacing().interact_size.y));
    let sign = ui.add_sized(size, Button::new(text).truncate());
    let label = format!("Keep rule: {}", word(info));
    sign.widget_info(|| WidgetInfo::labeled(Role::Button, true, label.as_str()));
    let sign = Tip::new("Keep rule of the track").text(told(info)).show(sign);
    ui.spacing_mut().button_padding = kept;
    sign.clicked()
}

/// Whether a person has to look: data went unread, or is about to.
fn is_wrong(info: &KeepRuleInfoOwned) -> bool {
    let Some(held) = &info.held else { return false };
    held.is_stopped || held.unread.get() > 0 || is_behind(info, held) || held.readers.iter().any(|reader| reader.is_lost)
}

/// Whether half of what may wait does.
fn is_behind(info: &KeepRuleInfoOwned, held: &KeepHeldOwned) -> bool {
    held.waiting.get() > 0 && held.waiting + held.waiting >= info.rule.wait_max
}

/// How the rule stands, in one short word.
fn word(info: &KeepRuleInfoOwned) -> &'static str {
    let held = info.held.as_ref();
    match info.works {
        _ if held.is_some_and(|held| held.is_stopped) => "stopped",
        KeepWorks::OnDisk => "no effect",
        KeepWorks::NextRecording | KeepWorks::AfterThisRecording => "next time",
        KeepWorks::Now if is_wrong(info) => "behind",
        KeepWorks::Now => "on",
        KeepWorks::Unknown(_) => "unknown",
    }
}

/// What the tooltip says: the rule, whether it works, and what the track holds.
pub(super) fn told(info: &KeepRuleInfoOwned) -> String {
    let works = match info.works {
        KeepWorks::Now => "At work in the recording that runs.",
        KeepWorks::NextRecording => "Begins with the next recording of the track.",
        KeepWorks::AfterThisRecording => "The recording that runs began without the rule and keeps all: it begins with the next one.",
        KeepWorks::OnDisk if info.rule.disk == KeepDisk::Nothing => {
            "The project lies in a file and the rule wants nothing on the disk, so all of the track stays: choose another way to the disk."
        }
        KeepWorks::OnDisk => {
            "The project moved from memory to a file while it recorded, so all of the track stays: save it once nothing is recorded, and the rule works."
        }
        KeepWorks::Unknown(_) => "Whether it works only a newer version can tell.",
    };
    let held = info.held.as_ref().map(state).unwrap_or_default();
    format!("Keeps {}.\n{works}{held}\nA click changes it.", brief(&info.rule))
}

/// What the track holds, what went and who holds data back.
pub(super) fn state(held: &KeepHeldOwned) -> String {
    let mut lines = vec![format!(
        "\nHolds {} of newest data and {} around {} places. {} went for good.",
        bytes(held.newest),
        bytes(held.kept),
        held.stretches.get(),
        bytes(held.dropped)
    )];
    if held.before_rule.get() > 0 {
        lines.push(format!("{} from before the rule stay.", bytes(held.before_rule)));
    }
    if let Some(reader) = held.readers.iter().find(|reader| reader.holds) {
        let why = if reader.is_lost {
            "which failed: attach it again or detach it"
        } else {
            "which has not read them yet"
        };
        lines.push(format!("{} wait for {}, {why}.", bytes(held.waiting), reader.name.as_str()));
    }
    if held.unread.get() > 0 {
        lines.push(format!("{} went before every decoder had read them.", bytes(held.unread)));
    }
    if held.not_kept.get() > 0 {
        lines.push(format!("{} places were to be kept and are not: gone already, or no room.", held.not_kept.get()));
    }
    lines.push(if held.writes_window {
        "The newest data goes to the disk at once too.".to_owned()
    } else {
        "The newest data is in RAM until the recording is saved or closed.".to_owned()
    });
    if held.is_stopped {
        lines.push("The recording stopped, as a decoder was too far behind.".to_owned());
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::super::form;
    use super::*;
    use sw_api::sw_session_api::KeepReaderOwned;
    use sw_api_types::ww_si::Count;
    use sw_api_types::{RunId, TrackId};
    use ww_api::prelude::MaxLen;

    fn held() -> KeepHeldOwned {
        KeepHeldOwned {
            run: RunId { record: [1; 16], nonce: 1 },
            newest: Count::new(20 << 20),
            waiting: Count::new(0),
            kept: Count::new(64 << 10),
            stretches: Count::new(2),
            before_rule: Count::new(0),
            dropped: Count::new(100 << 20),
            unread: Count::new(0),
            not_kept: Count::new(0),
            readers: MaxLen::new(Vec::new()).expect("none"),
            is_stopped: false,
            writes_window: false,
        }
    }

    fn info(works: KeepWorks, held: Option<KeepHeldOwned>) -> KeepRuleInfoOwned {
        KeepRuleInfoOwned { track: TrackId(1), rule: form::first(), works, held }
    }

    #[test]
    fn the_sign_says_how_the_rule_stands() {
        assert_eq!(word(&info(KeepWorks::NextRecording, None)), "next time");
        assert_eq!(word(&info(KeepWorks::OnDisk, None)), "no effect");
        assert_eq!(word(&info(KeepWorks::Now, Some(held()))), "on");
        let behind = KeepHeldOwned { waiting: Count::new(40 << 20), ..held() };
        assert_eq!(word(&info(KeepWorks::Now, Some(behind))), "behind");
        let stopped = KeepHeldOwned { is_stopped: true, ..held() };
        assert_eq!(word(&info(KeepWorks::NextRecording, Some(stopped))), "stopped");
    }

    #[test]
    fn the_tooltip_says_that_the_newest_data_is_on_the_disk() {
        let on_disk = KeepHeldOwned { writes_window: true, ..held() };
        let told = told(&info(KeepWorks::Now, Some(on_disk)));
        assert!(told.contains("The newest data goes to the disk at once too."), "{told}");
    }

    #[test]
    fn the_tooltip_names_who_holds_data_back() {
        let reader = KeepReaderOwned {
            name: MaxLen::new("decoder-1 UART".to_owned()).expect("short"),
            read_to: None,
            holds: true,
            is_lost: true,
        };
        let waits = KeepHeldOwned {
            waiting: Count::new(12 << 20),
            readers: MaxLen::new(vec![reader]).expect("one"),
            ..held()
        };
        let told = told(&info(KeepWorks::Now, Some(waits)));
        assert!(
            told.contains("Holds 20 MiB of newest data and 64 KiB around 2 places. 100 MiB went for good."),
            "{told}"
        );
        assert!(told.contains("The newest data is in RAM until the recording is saved or closed."), "{told}");
        assert!(told.contains("12 MiB wait for decoder-1 UART, which failed"), "{told}");
    }
}
