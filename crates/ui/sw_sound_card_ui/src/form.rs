//! The forms of the view: the format a recording asks for, picked from what the device takes, and how the person set
//! up each input on the hardware (input kind, gain, +48 V, pad, a note), which each recording keeps.

use egui::{ComboBox, DragValue, Response, TextEdit, Ui, WidgetInfo, WidgetType};
use eventfull_audio_in::{CHANNEL_NOTE_MAX, ChannelSetupOwned, Format, Gain, InputKind, SetupOwned};
use ve_theme::UiExt as _;

/// Width of a small combo box, in points.
const COMBO_WIDTH: f32 = 96.0;
/// Width of the format's combo box, in points.
const FORMAT_WIDTH: f32 = 300.0;
/// Width of a channel's note, in points.
const NOTE_WIDTH: f32 = 220.0;

/// The input kinds the form lists.
const KINDS: [InputKind; 4] = [InputKind::NotGiven, InputKind::Mic, InputKind::Line, InputKind::Instrument];

/// Names the control `response` `name` for screen readers and tests.
pub(crate) fn name(response: &Response, kind: WidgetType, name: &str) {
    response.widget_info(|| WidgetInfo::labeled(kind, response.enabled(), name));
}

/// A combo box named `label`, showing `selected`, about `about`.
fn combo(ui: &mut Ui, label: &str, (selected, width): (String, f32), about: &str, options: impl FnOnce(&mut Ui)) {
    let combo = ComboBox::from_id_salt(("sound-card", label))
        .width(width)
        .selected_text(selected)
        .show_ui(ui, options)
        .response;
    name(&combo, WidgetType::ComboBox, label);
    combo.on_hover_text(about);
}

/// The format a recording asks for, `chosen`, among the formats the device takes, `offered`.
pub(crate) fn format(ui: &mut Ui, chosen: &mut Option<Format>, offered: &[Format]) {
    let shown = chosen.map_or_else(|| "none".to_owned(), |format| format.to_string());
    let about = "The format a recording asks for, exactly as the device delivers it: nothing is converted";
    combo(ui, "Format", (shown, FORMAT_WIDTH), about, |ui| {
        ui.selectable_value(chosen, None, "none").on_hover_text("No format: the card is not recorded");
        for format in offered {
            ui.selectable_value(chosen, Some(*format), format.to_string());
        }
    });
}

/// The text of an `Option<bool>` setting, `on` and `off` naming its states.
fn tri_text(value: Option<bool>, (on, off): (&str, &str)) -> String {
    match value {
        None => "not given".to_owned(),
        Some(true) => on.to_owned(),
        Some(false) => off.to_owned(),
    }
}

/// A setting that is on, off or not given, named `label`.
fn tri(ui: &mut Ui, label: &str, value: &mut Option<bool>, states: (&str, &str), about: &str) {
    combo(ui, label, (tri_text(*value, states), COMBO_WIDTH), about, |ui| {
        for each in [None, Some(true), Some(false)] {
            ui.selectable_value(value, each, tri_text(each, states));
        }
    });
}

/// The gain of a channel in decibels, `None` when the person does not know it.
fn gain(ui: &mut Ui, channel: &str, gain: &mut Option<Gain>) {
    let mut known = gain.is_some();
    let check = ui.checkbox(&mut known, "gain");
    name(&check, WidgetType::Checkbox, &format!("Gain of {channel} known"));
    check.on_hover_text("Whether you know the gain knob's setting in decibels");
    if !known {
        *gain = None;
        return;
    }
    let mut level = gain.map_or(0.0, |gain| gain.get());
    let drag = ui.add(DragValue::new(&mut level).suffix(" dB").speed(0.5));
    name(&drag, WidgetType::DragValue, &format!("Gain of {channel}"));
    drag.on_hover_text("The gain knob's setting, in decibels (dB)");
    *gain = Gain::try_new(level).ok().or(*gain);
}

/// The row of one channel, `channel` ("channel 1"), shown as `shown` ("channel 1 (Inst 1)"), set up as `setup`.
fn channel_row(ui: &mut Ui, (channel, shown): (&str, &str), setup: &mut ChannelSetupOwned) {
    ui.horizontal_wrapped(|ui| {
        ui.label(shown).on_hover_text("The channel, from 1, with the name its driver gives it");
        ui.muted_label("input");
        let about = "What the input is set to take on the hardware: a microphone, a line level or an instrument";
        combo(ui, &format!("Input of {channel}"), (setup.input.to_string(), COMBO_WIDTH), about, |ui| {
            for kind in KINDS {
                ui.selectable_value(&mut setup.input, kind, kind.to_string());
            }
        });
        gain(ui, channel, &mut setup.gain);
        ui.muted_label("+48 V");
        let phantom = format!("+48 V of {channel}");
        tri(ui, &phantom, &mut setup.phantom, ("on", "off"), "Whether +48 V phantom power is on");
        ui.muted_label("pad");
        tri(ui, &format!("Pad of {channel}"), &mut setup.pad, ("in", "out"), "Whether the input's pad is in");
        ui.muted_label("note");
        let note = ui.add(TextEdit::singleline(&mut setup.note).desired_width(NOTE_WIDTH).char_limit(CHANNEL_NOTE_MAX));
        name(&note, WidgetType::TextEdit, &format!("Note of {channel}"));
        note.on_hover_text(format!(
            "What else to keep with the recording: a knob's position, the sensor wired, at most {CHANNEL_NOTE_MAX} bytes"
        ));
    });
}

/// `setup` with an empty entry for each channel up to `channels`: the form's rows.
pub(crate) fn padded(setup: &SetupOwned, channels: usize) -> SetupOwned {
    let mut padded = setup.clone();
    if padded.channels.len() < channels {
        padded.channels.resize_with(channels, ChannelSetupOwned::default);
    }
    padded
}

/// The setup of each of `names.len()` channels, named by the driver as `names`.
pub(crate) fn setup(ui: &mut Ui, setup: &mut SetupOwned, names: &[String]) {
    *setup = padded(setup, names.len());
    if names.is_empty() {
        ui.muted_label("The card names no channels: set a format first.");
        return;
    }
    for (index, (channel, driver)) in setup.channels.iter_mut().zip(names).enumerate() {
        let label = format!("channel {}", index + 1);
        let shown = if driver.is_empty() {
            label.clone()
        } else {
            format!("{label} ({driver})")
        };
        channel_row(ui, (&label, &shown), channel);
    }
}
