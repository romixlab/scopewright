//! The recording settings fold: the format (only those the device took), the period, the device's gain and mute, and
//! how each input is set on the hardware. Each change goes to the card at once: a pick or a click when made, a typed
//! value when its field is left.

use crate::look::{self, mono, row, toned};
use crate::view::{Asked, Form, View};
use egui::{ComboBox, DragValue, Grid, Response, RichText, TextEdit, Ui, WidgetType};
use eventfull_audio_in::{CHANNEL_NOTE_MAX, ChannelSetupOwned, Format, Gain, InputKind, Period, SetupOwned};
use exact_units::Nanos;
use sw_api::sw_session_api::SourceTakesOwned;
use sw_audio_in::{Act, Card, Phase, words};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// Width of a small combo box, in points.
const COMBO_WIDTH: f32 = 96.0;
/// Width of the format's combo box, in points.
const FORMAT_WIDTH: f32 = 260.0;
/// Narrowest the note field gets, in points; it fills the rest of its row.
const NOTE_WIDTH: f32 = 140.0;
/// The shortest period one may ask, in milliseconds.
const ASKED_MIN: f64 = 1.0;
/// The longest period one may ask, in milliseconds.
const ASKED_MAX: f64 = 500.0;

/// The input kinds the form lists.
const KINDS: [InputKind; 4] = [InputKind::NotGiven, InputKind::Mic, InputKind::Line, InputKind::Instrument];

/// The settings fold of `card`, edited in `form`; one line, fixed, while it records or just stopped.
pub(crate) fn fold(ui: &mut Ui, view: &View, card: &Card, form: &mut Form, phase: Phase, asked: &mut Option<Asked>) {
    let live = matches!(phase, Phase::Recording | Phase::Stopped);
    let summary = if live {
        summary(card, phase)
    } else {
        "kept with the endpoint: every client and agent sees the same".to_owned()
    };
    let why = if view.card().is_none() {
        Some("Kept for the device: settings change once it is connected")
    } else if phase == Phase::Recording {
        Some("Fixed while recording: Stop to change them")
    } else if view.waiting.is_some() {
        Some("A request waits for its answer")
    } else {
        None
    };
    let about = "What a recording of this card asks for, kept with its endpoint";
    look::fold(
        ui,
        "settings",
        live,
        |ui| look::title(ui, "Recording settings", &summary, about),
        |ui| {
            if view.card().is_none() {
                ui.multiply_opacity(look::KEPT_OPACITY);
            }
            let mut wanted = None;
            let settings = ui.add_enabled_ui(why.is_none(), |ui| {
                wanted = format_row(ui, card, form, why).or_else(|| period_row(ui, card, form, why));
            });
            if why.is_some() {
                Tip::default().off_because(why).show(settings.response);
            }
            wanted = wanted.or_else(|| tracks(ui, card, form.format, why));
            let device = device_why(view, phase);
            if view.card().is_some() {
                wanted = wanted.or_else(|| gain_row(ui, card, device)).or_else(|| mute_row(ui, card, device));
            } else {
                for name in ["Device gain", "Device mute"] {
                    row(ui, name, |ui| ui.muted_label("read from the device when it is back"));
                }
            }
            let wired = ui.add_enabled_ui(why.is_none(), |ui| {
                wanted = wanted.take().or_else(|| hardware(ui, card, form, why));
            });
            if why.is_some() {
                Tip::default().off_because(why).show(wired.response);
            }
            if let Some(act) = wanted {
                *asked = Some(Asked::Act(act));
            }
        },
    );
}

/// The settings in one line.
fn summary(card: &Card, phase: Phase) -> String {
    let format = card.format.map_or_else(|| "no format".to_owned(), |format| words::format(&format));
    let period = match card.period {
        Period::Default | Period::Unknown(_) => card.probe.periods.default,
        Period::Minimum => card.probe.periods.min,
        Period::Asked { period } => period,
    };
    let gain = card
        .state
        .volume
        .as_ref()
        .map_or_else(|| "no gain stage".to_owned(), |volume| format!("gain {}", words::gain(volume.master)));
    let fixed = if phase == Phase::Recording {
        " · fixed while recording"
    } else {
        ""
    };
    let tracks = card
        .takes
        .as_ref()
        .map(sw_panels::take_layout_summary)
        .map_or_else(String::new, |tracks| format!(" · {tracks}"));
    format!("{format} · period {} · {gain}{tracks}{fixed}", words::millis(period))
}

/// Why the device's gain and mute cannot be set now; `None` when they can.
fn device_why(view: &View, phase: Phase) -> Option<&'static str> {
    if view.card().is_none() {
        Some("Gain and mute need the device: it is not connected")
    } else if phase == Phase::Recording {
        Some("Fixed while recording: a change would scale the take midway; Stop first")
    } else if view.waiting.is_some() {
        Some("A request waits for its answer")
    } else {
        None
    }
}

/// The format a recording asks for, among those the device took.
fn format_row(ui: &mut Ui, card: &Card, form: &mut Form, why: Option<&str>) -> Option<Act> {
    row(ui, "Format", |ui| {
        let before = form.format;
        let shown = form.format.map_or_else(|| "none".to_owned(), |format| words::format(&format));
        let combo = ComboBox::from_id_salt("audio-input-format")
            .width(FORMAT_WIDTH)
            .selected_text(mono(shown))
            .show_ui(ui, |ui| {
                let none = ui.selectable_value(&mut form.format, None, "none");
                Tip::new("No format").text("The card is not recorded").show(none);
                for format in &card.probe.formats {
                    ui.selectable_value(&mut form.format, Some(*format), mono(words::format(format)));
                }
            })
            .response;
        look::name(&combo, WidgetType::ComboBox, "Format");
        disabled(
            combo,
            "Format",
            "The format a recording asks for, exactly as the device delivers it: nothing is converted",
            why,
        );
        ui.small("only formats the device took; or pick a probe row");
        (form.format != before).then_some(Act::Format(form.format))
    })
}

/// The period a recording asks for: the device's default, its shortest, or one asked in milliseconds.
fn period_row(ui: &mut Ui, card: &Card, form: &mut Form, why: Option<&str>) -> Option<Act> {
    let periods = card.probe.periods;
    row(ui, "Period", |ui| {
        let mut act = None;
        let default = ui.radio(form.period == Period::Default, format!("Default {}", words::millis(periods.default)));
        look::name(&default, WidgetType::RadioButton, "Default period");
        if disabled(default, "Default period", "The device's own period", why).clicked() {
            form.period = Period::Default;
            act = Some(Act::Period(Period::Default));
        }
        let shortest = ui.radio(form.period == Period::Minimum, format!("Shortest {}", words::millis(periods.min)));
        look::name(&shortest, WidgetType::RadioButton, "Shortest period");
        if disabled(shortest, "Shortest period", "What the device takes at least: less latency, more wake-ups", why).clicked() {
            form.period = Period::Minimum;
            act = Some(Act::Period(Period::Minimum));
        }
        let mut chosen = matches!(form.period, Period::Asked { .. });
        let asked = ui.radio_value(&mut chosen, true, "");
        look::name(&asked, WidgetType::RadioButton, "Asked period");
        let drag = ui.add(DragValue::new(&mut form.asked).range(ASKED_MIN..=ASKED_MAX).speed(0.1).max_decimals(2));
        look::name(&drag, WidgetType::DragValue, "Period asked, ms");
        ui.label("ms");
        ui.small("the device may round it up");
        form.editing |= drag.changed();
        let asked_period = Period::Asked { period: Nanos::new((form.asked * 1e6) as u64) };
        if disabled(asked, "Asked period", "A period of your own, in milliseconds", why).clicked() {
            act = Some(Act::Period(asked_period));
        }
        let drag = disabled(drag, "Asked period", "In milliseconds (ms)", why);
        if drag.drag_stopped() || drag.lost_focus() {
            form.editing = false;
            act = Some(Act::Period(asked_period));
        }
        if let Some(Act::Period(period)) = act {
            form.period = period;
        }
        act
    })
}

/// Which channels a recording keeps and the tracks they go onto (TL-296); shown at the default layout, off, while the
/// session does not list the card's samples. Before a format is set, the channels are those of the device's own.
fn tracks(ui: &mut Ui, card: &Card, format: Option<Format>, why: Option<&str>) -> Option<Act> {
    let unlisted = card.takes.is_none().then_some("The session does not list the card's samples yet");
    let format = format.or(card.format).or(card.probe.device_format);
    let layout = card.takes.as_ref().map(|takes| takes.layout.clone()).unwrap_or_default();
    let takes = SourceTakesOwned { channels: format.map(|format| format.channels), layout };
    sw_panels::take_layout(ui, &takes, why.or(unlisted)).map(Act::LayOut)
}

/// The device's gain stage now, and setting it to 0 dB.
fn gain_row(ui: &mut Ui, card: &Card, why: Option<&'static str>) -> Option<Act> {
    row(ui, "Device gain", |ui| {
        let Some(volume) = &card.state.volume else {
            ui.muted_label("the device has no gain stage");
            return None;
        };
        let level = RichText::new(words::gain(volume.master)).strong();
        if volume.master.get() == 0.0 {
            ui.label(level);
        } else {
            toned(ui, Tone::Warn, level);
        }
        let channels: Vec<String> = volume
            .channels
            .iter()
            .enumerate()
            .map(|(at, gain)| format!("ch {} {}", at + 1, words::gain(*gain)))
            .collect();
        let place = card
            .probe
            .controls
            .volume
            .map_or("", |range| if range.hardware { " · in the device" } else { " · in the system" });
        ui.muted_label(format!("master · {}{place}", channels.join(" · ")));
        let flat = volume.master.get() == 0.0 && volume.channels.iter().all(|gain| gain.get() == 0.0);
        let why = why.or(flat.then_some("Already at 0 dB: the device passes the samples as they are"));
        let zero = Gain::try_new(0.0).ok()?;
        right(ui, "sets every channel", |ui| {
            let set = ui.add(ActionButton::new("Set to 0 dB", "Sets the device's master gain to 0 dB").disabled_because(why));
            look::name(&set, WidgetType::Button, "Set to 0 dB");
            set.clicked().then_some(Act::Gain { gain: zero, channel: None })
        })
    })
}

/// Whether the device is muted, and muting or unmuting it.
fn mute_row(ui: &mut Ui, card: &Card, why: Option<&'static str>) -> Option<Act> {
    row(ui, "Device mute", |ui| {
        let Some(muted) = card.state.mute else {
            ui.muted_label("the device has no mute");
            return None;
        };
        if muted {
            toned(ui, Tone::Warn, RichText::new("on").strong());
        } else {
            ui.label("off");
        }
        let (text, about) = if muted {
            ("Unmute", "Unmutes the device")
        } else {
            ("Mute", "Mutes the device: it delivers silence")
        };
        right(ui, "mutes in the device", |ui| {
            let button = ui.add(ActionButton::new(text, about).disabled_because(why));
            look::name(&button, WidgetType::Button, text);
            button.clicked().then_some(Act::Mute(!muted))
        })
    })
}

/// `button` drawn at the row's right with `hint` after it.
fn right<R>(ui: &mut Ui, hint: &str, button: impl FnOnce(&mut Ui) -> R) -> R {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.small(hint);
        button(ui)
    })
    .inner
}

/// How each input is set on the hardware, which no driver reports; kept with each recording.
fn hardware(ui: &mut Ui, card: &Card, form: &mut Form, why: Option<&str>) -> Option<Act> {
    ui.horizontal(|ui| {
        Tip::new("On the hardware")
            .text("How the inputs are set on the card itself, which no driver reports: each recording keeps it with its source")
            .show(ui.label("On the hardware"));
        ui.small("what no driver reports, kept with each recording");
    });
    let names = channel_names(card, form.format);
    form.setup = padded(&form.setup, names.len());
    if names.is_empty() {
        ui.muted_label("The card names no channels: set a format first.");
        return None;
    }
    let mut commit = false;
    Grid::new("audio-input-hardware").num_columns(6).show(ui, |ui| {
        for head in ["Ch", "Input", "Gain knob", "+48 V", "Pad", "Note: what is wired, a knob's position"] {
            ui.small(head);
        }
        ui.end_row();
        for (index, (channel, driver)) in form.setup.channels.iter_mut().zip(&names).enumerate() {
            let label = format!("channel {}", index + 1);
            let shown = ui.label((index + 1).to_string());
            if !driver.is_empty() {
                Tip::new(label.as_str()).text(driver.as_str()).show(shown);
            }
            let edit = channel_row(ui, &label, channel, why);
            commit |= edit.commit;
            form.editing |= edit.typing;
            ui.end_row();
        }
    });
    if !commit {
        return None;
    }
    form.editing = false;
    (form.setup != padded(&card.setup, names.len())).then(|| Act::Setup(form.setup.clone()))
}

/// What a change to a channel's row came to.
#[derive(Default)]
struct Edit {
    /// A value is done: picked, clicked, or its field left.
    commit: bool,
    /// A field is being typed in.
    typing: bool,
}

/// The row of one channel, `channel` ("channel 1"), set up as `setup`.
fn channel_row(ui: &mut Ui, channel: &str, setup: &mut ChannelSetupOwned, why: Option<&str>) -> Edit {
    let mut edit = Edit::default();
    let before = setup.clone();
    let about = "What the input is set to take on the hardware: a microphone, a line level or an instrument";
    let input = ComboBox::from_id_salt(("audio-input-kind", channel))
        .width(COMBO_WIDTH)
        .selected_text(setup.input.to_string())
        .show_ui(ui, |ui| {
            for kind in KINDS {
                ui.selectable_value(&mut setup.input, kind, kind.to_string());
            }
        })
        .response;
    look::name(&input, WidgetType::ComboBox, &format!("Input of {channel}"));
    disabled(input, "Input", about, why);
    ui.horizontal(|ui| {
        let mut known = setup.gain.is_some();
        let check = ui.checkbox(&mut known, "");
        look::name(&check, WidgetType::Checkbox, &format!("Gain of {channel} known"));
        disabled(check, "Gain known", "Whether you know the gain knob's setting in decibels", why);
        let mut level = setup.gain.map_or(0.0, |gain| gain.get());
        let drag = ui.add_enabled(known, DragValue::new(&mut level).suffix(" dB").speed(0.5));
        look::name(&drag, WidgetType::DragValue, &format!("Gain of {channel}"));
        let unknown = (!known).then_some("the gain is not known. Tick the box first.");
        let tip = Tip::new("Gain knob").text("Its setting, in decibels (dB)");
        let drag = tip.off_because(why.or(unknown)).show(drag);
        edit.typing |= drag.changed();
        edit.commit |= drag.drag_stopped() || drag.lost_focus();
        setup.gain = if known {
            Gain::try_new(level).ok().or(setup.gain).or(Gain::try_new(0.0).ok())
        } else {
            None
        };
    });
    tri(
        ui,
        &format!("+48 V of {channel}"),
        &mut setup.phantom,
        ("on", "off"),
        "Whether +48 V phantom power is on",
        why,
    );
    tri(
        ui,
        &format!("Pad of {channel}"),
        &mut setup.pad,
        ("in", "out"),
        "Whether the input's pad is in",
        why,
    );
    let note = ui.add(
        TextEdit::singleline(&mut setup.note)
            .desired_width(ui.available_width().max(NOTE_WIDTH))
            .char_limit(CHANNEL_NOTE_MAX)
            .hint_text("not wired"),
    );
    look::name(&note, WidgetType::TextEdit, &format!("Note of {channel}"));
    let about = format!("What else to keep with the recording: a knob's position, the sensor wired, at most {CHANNEL_NOTE_MAX} bytes");
    let note = disabled(note, "Note", &about, why);
    edit.typing |= note.changed();
    edit.commit |= note.lost_focus();
    let picked = before.input != setup.input || before.phantom != setup.phantom || before.pad != setup.pad;
    let gain_toggled = before.gain.is_some() != setup.gain.is_some();
    edit.commit |= picked || gain_toggled;
    edit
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
fn tri(ui: &mut Ui, label: &str, value: &mut Option<bool>, states: (&str, &str), about: &str, why: Option<&str>) {
    let combo = ComboBox::from_id_salt(("audio-input", label))
        .width(COMBO_WIDTH)
        .selected_text(tri_text(*value, states))
        .show_ui(ui, |ui| {
            for each in [None, Some(true), Some(false)] {
                ui.selectable_value(value, each, tri_text(each, states));
            }
        })
        .response;
    look::name(&combo, WidgetType::ComboBox, label);
    disabled(combo, label, about, why);
}

/// The card of the control `name`, and why it is off while it is.
fn disabled(response: Response, name: &str, about: &str, why: Option<&str>) -> Response {
    Tip::new(name).text(about).off_because(why).show(response)
}

/// The name of each channel of `format`, or of the card's device format, from the driver where it gives one.
fn channel_names(card: &Card, format: Option<Format>) -> Vec<String> {
    let format = format.or(card.format).or(card.probe.device_format);
    let channels = format.map_or(card.probe.channel_names.len(), |format| usize::from(format.channels.get()));
    (0..channels).map(|at| card.probe.channel_names.get(at).cloned().unwrap_or_default()).collect()
}

/// `setup` with an empty entry for each channel up to `channels`: the form's rows.
fn padded(setup: &SetupOwned, channels: usize) -> SetupOwned {
    let mut padded = setup.clone();
    if padded.channels.len() < channels {
        padded.channels.resize_with(channels, ChannelSetupOwned::default);
    }
    padded
}
