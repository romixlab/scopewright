//! Preview: the one control that listens to a sound card without recording it, and stops it again (REC-13). Each card has
//! its own, as some can be heard beside other programs and some are taken from them meanwhile.

use crate::drawn::Drawn;
use crate::model::Key;
use crate::verdict::Heard;
use egui::{Id, Response, Role, Ui, WidgetInfo};
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::{InputInfoOwned, InputState, SourceInfoOwned};
use ve_theme::props::ToggleChip;

/// The control's label.
const PREVIEW: &str = "Preview";
/// What a click does while it is on.
const STOP: &str = "Stops listening. A recording is not affected.";
/// What it does with a card the system shares.
const BESIDE: &str = "Shows the level and saves nothing. Other programs keep the input. It is off again once this panel closes.";
/// What it does with a headset that has another profile for its microphone.
const PROFILE: &str = "The headset may play in its call quality meanwhile.";
/// What it does with a card that can only be opened alone.
const TAKES: &str = "Shows the level and saves nothing. It takes the card from other programs meanwhile, what they play on it \
                     too. It is off again once this panel closes.";
/// Why it is off while the input records.
const RECORDS: &str = "The input records: its level shows without Preview";
/// Why an input whose recording did not go on cannot be heard.
const STUCK: &str = "Its recording did not go on: Record on tries it again";
/// Why it is off while the device is away.
const AWAY: &str = "The input is not connected";

/// The Preview of the input called `name`, for it and for a camera alike: a click turns `on` over, as `tip` says, unless it is
/// off because of `why`. It reads "Preview" and is named after its input, so that a screen reader tells those of a panel apart.
pub fn preview_chip(ui: &mut Ui, (on, name): (&mut bool, &str), (tip, why): (&str, Option<String>)) -> Response {
    let is_enabled = why.is_none();
    let shown = ui.add(ToggleChip::new(on, PREVIEW).tooltip(tip).disabled_because(why));
    shown.widget_info(|| WidgetInfo::selected(Role::CheckBox, is_enabled, *on, format!("{PREVIEW} {name}")));
    shown
}

/// Draws Preview of `source`, the input of `info`; nothing for one that is listened to by itself.
pub(crate) fn preview(ui: &mut Ui, drawn: &mut Drawn<'_>, (source, info): (&SourceInfoOwned, &InputInfoOwned)) {
    if !info.listens_when_asked {
        return;
    }
    let key = Key::of(&info.source);
    let was = drawn.view.previews.contains(&key);
    let mut on = was;
    let why = if drawn.shown.records(&info.source) {
        Some(RECORDS)
    } else if info.stuck.is_some() {
        Some(STUCK)
    } else if matches!(info.state, InputState::Absent | InputState::Waiting) {
        Some(AWAY)
    } else {
        None
    };
    preview_chip(ui, (&mut on, source.name.as_str()), (&tip(info, was), why.map(str::to_owned)));
    if on == was {
        return;
    }
    if on {
        let last = last_reading(drawn, &key);
        ui.data_mut(|data| data.insert_temp(asked_at(&key), last));
        drawn.view.previews.insert(key);
    } else {
        drawn.view.previews.remove(&key);
    }
    // what is listened to follows with the next frame
    // spirit-level: allow(egui-repaint-every-frame) reached only in the frame of a click on Preview
    ui.ctx().request_repaint();
}

/// What a click on Preview does while it is `on` or not.
fn tip(info: &InputInfoOwned, on: bool) -> String {
    match &info.sharing {
        _ if on => STOP.to_owned(),
        Some(sharing) if sharing.switches_profile => format!("{BESIDE} {PROFILE}"),
        Some(_) => BESIDE.to_owned(),
        None => TAKES.to_owned(),
    }
}

/// Whether the programs that use the input of `info` were asked to give it up, by a recording or by Preview: what the
/// last reading says is then their answer. Preview asks nothing of them where the system shares the input.
pub(crate) fn is_tried(ui: &Ui, drawn: &Drawn<'_>, info: &InputInfoOwned) -> bool {
    let key = Key::of(&info.source);
    if drawn.view.refused.contains(&key) {
        return true;
    }
    if info.sharing.is_some() || !drawn.view.previews.contains(&key) {
        return false;
    }
    // the stream that takes it answers with the first reading after the click
    let asked: Option<Option<SessionTime>> = ui.data(|data| data.get_temp(asked_at(&key)));
    asked != Some(last_reading(drawn, &key))
}

/// The time of the last reading of the input `key`; `None` before the first.
fn last_reading(drawn: &Drawn<'_>, key: &Key) -> Option<SessionTime> {
    drawn.view.heard.get(key).and_then(Heard::last).map(|reading| reading.at)
}

/// Where the time of the last reading before Preview of the input `key` was turned on is kept.
fn asked_at(key: &Key) -> Id {
    Id::unique(("record.preview", key.role.as_str(), key.path.as_str()))
}
