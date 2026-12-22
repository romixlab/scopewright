//! The role's place among the PC's endpoints: the person's label of its device in the header, and the menu that binds
//! the role to another endpoint.

use crate::view::{Asked, View};
use egui::{Button, Popup, Response, Ui, WidgetType};
use sw_audio_in::place::{Label, Listed, Place};
use sw_audio_in::{Act, Card, Phase};
use ve_theme::props::TextField;
use ve_theme::{ActionButton, UiExt as _};

/// Width of the label's field, in points.
const LABEL_WIDTH: f32 = 104.0;

/// The field of the person's label of the device `view`'s role is bound to; while the device is gone, of `card`'s, as
/// last seen.
pub(crate) fn label(ui: &mut Ui, view: &View, card: Option<&Card>, asked: &mut Option<Asked>) {
    let last = card.map(|card| card.probe.endpoint.id.as_str());
    let listed = match &view.place {
        Some(Ok(place)) => place
            .bound(last)
            .ok_or("The device is not in the hub's list: its label is kept, and changes once it is back"),
        Some(Err(_)) => Err("The hub's device list could not be read"),
        None => Err("The hub's device list is being read"),
    };
    let text = listed.ok().and_then(|listed| listed.label.as_deref()).unwrap_or_default();
    let field = TextField::new(text)
        .label(format!("Label of {}", view.role))
        .hint("label")
        .tooltip("Your own words for this device, such as \"bench mic\"; empty removes them. The Devices tool shows them too")
        .width(LABEL_WIDTH)
        .id_salt(("audio-input-label", &view.role))
        .trim()
        .disabled_because(listed.as_ref().err().copied());
    let response = field.show(ui);
    let (Some(typed), Ok(listed)) = (&response.committed, listed) else {
        return;
    };
    let text = (!typed.is_empty()).then(|| Label::new(typed.clone())).transpose();
    match text {
        Ok(text) => *asked = Some(Asked::Act(Act::Label { key: listed.key.clone(), text })),
        Err(_too_long) => response.refuse(ui.ctx()),
    }
}

/// The button that opens the menu of the other endpoints; a click on one asks to bind the role to it.
pub(crate) fn bind(ui: &mut Ui, view: &View, asked: &mut Option<Asked>) {
    let place = view.place.as_ref().and_then(|place| place.as_ref().ok());
    let off = blocked(view, place);
    let off = off.map(|why| match unlisted(view) {
        Some(unlisted) if place.is_some_and(|place| place.others().next().is_none()) => {
            format!("No sound card is listed: {unlisted}")
        }
        _ => why.to_owned(),
    });
    let button = ActionButton::new(
        "Bind to another endpoint…",
        "Opens the list of this PC's other endpoints: the role moves to the one you pick, its takes stay",
    );
    let button = ui.add(button.disabled_because(off));
    let Some(place) = place else {
        return;
    };
    Popup::menu(&button).show(|ui| {
        for listed in place.others() {
            if entry(ui, place, listed).clicked() {
                *asked = Some(Asked::Act(Act::Bind(listed.key.clone())));
                ui.close();
            }
        }
    });
}

/// Why the hub lists no sound card of this PC; `None` while it lists them or its list is not read.
pub(crate) fn unlisted(view: &View) -> Option<&str> {
    view.place.as_ref()?.as_ref().ok()?.unlisted.as_deref()
}

/// Why the role cannot move now; `None` when it can.
fn blocked(view: &View, place: Option<&Place>) -> Option<&'static str> {
    let Some(place) = place else {
        return Some("The hub's device list is not read yet");
    };
    if view.phase() == Phase::Recording {
        Some("Recording: stop first, then the role can move")
    } else if view.waiting.is_some() {
        Some("A request is on its way: wait for its answer")
    } else if place.others().next().is_none() {
        Some("This PC lists no other endpoint: connect one first")
    } else {
        None
    }
}

/// The menu's entry of `listed`: its name and device, off with the reason where the role cannot take it.
fn entry(ui: &mut Ui, place: &Place, listed: &Listed) -> Response {
    let name = format!("{} · {}", listed.name, listed.device);
    let why = place.refuses(listed);
    let about = match &listed.role {
        Some(role) => format!("Binds {} to it; {role} loses it and waits without a device", place.role),
        None => format!("Binds {} to it and opens it", place.role),
    };
    let button = Button::new(name.as_str()).shortcut_text(listed.role.clone().unwrap_or_default());
    let response = ui.add_enabled(why.is_none(), button);
    crate::look::name(&response, WidgetType::Button, &name);
    response.on_hover_text(about).on_disabled_hover_text(why.unwrap_or_default())
}

/// What the role's row says under the bind button.
pub(crate) fn hint(ui: &mut Ui) {
    ui.muted_label("or pick it in Devices: the role moves, its takes stay");
}
