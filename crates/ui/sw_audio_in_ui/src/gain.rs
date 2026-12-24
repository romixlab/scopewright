//! The gain in the computer and the mute of a sound card, which control sets its level, and the lines that say a gain
//! or a mute spoils a recording.
//!
//! The app cannot detect a knob. What eventfull knows of the card brings it, and the person's word in Set up goes
//! before that.

use crate::look::{self, mono, row, toned};
use crate::view::View;
use egui::{Slider, Ui, WidgetType};
use eventfull_audio_in::{Gain, VolumeOwned, VolumeRange};
use exact_units::Index;
use sw_audio_in::{Act, Card, words};
use sw_record_ui::{Help, LevelControl, Trouble};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};

/// The label of the button that sets the gain to 0 dB, here and beside its trouble.
const TO_ZERO: &str = "Set to 0 dB";
/// What that button does.
const TO_ZERO_TIP: &str = "Sets the device's own gain to 0 dB: samples pass unchanged.";
/// The label of the button that ends a mute.
const UNMUTE: &str = "Unmute";
/// What that button does.
const UNMUTE_TIP: &str = "Turns the input on";
/// Why the gain and Mute are off while the card records.
const SCALE: &str = "a change now would alter the scale halfway through the recording.";
/// Why they are off without the device.
const AWAY: &str = "the device is not connected.";
/// [Help::action] of the button that sets the gain to 0 dB.
const ZERO_ACTION: &str = "sound.gain-zero";
/// [Help::action] of the button that ends a mute.
const UNMUTE_ACTION: &str = "sound.unmute";

/// The gain while the person moves it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Draft {
    /// The level the slider stands at; `None` when it stands where the card does.
    level: Option<Gain>,
    /// Whether the slider is held or its field typed in.
    held: bool,
}

impl Draft {
    /// Follows the card again, unless the slider is held.
    pub(crate) fn follow(&mut self) {
        if !self.held {
            self.level = None;
        }
    }
}

/// Whether the device of `card` has a gain knob: what the person `told`, else what is known of the card; `None` when
/// nobody knows.
pub(crate) fn has_knob(card: &Card, told: Option<bool>) -> Option<bool> {
    let known = card.probe.quirks.iter().any(|quirk| quirk.what.contains("gain") && quirk.what.contains("knob"));
    let given = card.setup.channels.iter().any(|channel| channel.gain.is_some());
    told.or((known || given).then_some(true))
}

/// What sets the level of `card`, whose device has a `knob` or not.
pub(crate) fn control(card: &Card, knob: Option<bool>) -> LevelControl {
    match knob {
        Some(true) => LevelControl::Knob,
        Some(false) if card.state.volume.is_some() => LevelControl::Gain,
        Some(false) | None => LevelControl::Unknown,
    }
}

/// Why the card of `view` cannot be read; `None` while it can.
pub(crate) fn unreadable(view: &View) -> Option<String> {
    let why = view.reached.as_ref()?.as_ref().err()?;
    Some(format!("The sound card cannot be read: {why}"))
}

/// Why nothing of the card of `view` can be set; `None` while it is connected.
pub(crate) fn away(view: &View) -> Option<String> {
    view.card().is_none().then(|| unreadable(view).unwrap_or_else(|| AWAY.to_owned()))
}

/// Draws the gain and the mute of `card`, the card of `view`; what the person asked of it. `off` tells that the input
/// records.
pub(crate) fn gain(ui: &mut Ui, (view, card): (&View, &Card), (knob, draft): (Option<bool>, &mut Draft), off: Option<&str>) -> Vec<Act> {
    let away = away(view);
    let why = away.as_deref().or(off.map(|_| SCALE));
    let mut asked = gain_row(ui, card, (knob, draft), why);
    // Unmute stays on in a recording: until then it records silence.
    let muted = card.state.mute == Some(true);
    let why = if muted && view.card().is_some() { None } else { why };
    asked.extend(mute_row(ui, card, why));
    asked
}

/// The slider with its value, Set to 0 dB, and what the gain is for on this device.
fn gain_row(ui: &mut Ui, card: &Card, (knob, draft): (Option<bool>, &mut Draft), why: Option<&str>) -> Vec<Act> {
    row(ui, "Gain", |ui| {
        let Some(volume) = &card.state.volume else {
            Tip::new("Gain")
                .text("The driver offers no gain: the level is set on the device alone")
                .show(ui.muted_label("none in the computer"));
            return Vec::new();
        };
        let range = card.probe.controls.volume.filter(|range| range.min.get() < range.max.get());
        let moved = match range {
            Some(range) => slider(ui, volume.master, range, (draft, why)),
            None => {
                Tip::new("Gain")
                    .text("The device's own gain. The driver tells no range for it")
                    .show(ui.label(mono(shown(volume.master))));
                None
            }
        };
        let mut asked = to_zero(ui, volume, range, why);
        let advice = match knob {
            Some(true) => "keep 0 dB and use the knob",
            Some(false) => "this device has no knob",
            None => "say below whether the device has a knob",
        };
        Tip::new("Gain or knob")
            .text(
                "A knob on the device sets the level before it is measured. Gain in the computer comes after, so it cannot undo clipping.",
            )
            .show(ui.small(advice));
        // The field left by the click on the button: 0 dB counts.
        if asked.is_empty() {
            asked.extend(moved);
        }
        asked
    })
}

/// The slider over `range`, at `now` until it is moved; the gain once it is let go or its field is left.
fn slider(ui: &mut Ui, now: Gain, range: VolumeRange, (draft, why): (&mut Draft, Option<&str>)) -> Option<Act> {
    let mut level = draft.level.unwrap_or(now).get();
    let slider = Slider::new(&mut level, range.min.get()..=range.max.get())
        .step_by(f64::from(range.step.get()))
        .custom_formatter(|level, _| with_sign(level))
        .suffix(" dB");
    let response = ui.add_enabled(why.is_none(), slider);
    look::name(&response, WidgetType::Slider, "Gain");
    let place = if range.hardware {
        "The device's own gain"
    } else {
        "The gain the system applies"
    };
    let about = format!("{place}, {} to {}.", words::gain(range.min), words::gain(range.max));
    let response = Tip::new("Gain").text(about).off_because(why).show(response);
    if why.is_some() {
        // A control that goes off loses the focus: what was not let go before is not asked.
        *draft = Draft::default();
        return None;
    }
    if response.changed() {
        draft.level = Gain::try_new(level).ok();
    }
    draft.held = response.dragged() || response.has_focus();
    let done = response.drag_stopped() || response.lost_focus();
    let gain = draft.level.filter(|gain| done && *gain != now)?;
    Some(Act::Gain { gain, channel: None })
}

/// The button that sets every channel of `volume` to 0 dB; off where that changes nothing or `range` does not hold it.
fn to_zero(ui: &mut Ui, volume: &VolumeOwned, range: Option<VolumeRange>, why: Option<&str>) -> Vec<Act> {
    let outside = range.is_some_and(|range| range.min.get() > 0.0 || range.max.get() < 0.0);
    let why = why
        .or(off_zero(volume).is_none().then_some("it is at 0 dB already."))
        .or(outside.then_some("the device's gain does not reach 0 dB."));
    let set = ui.add(ActionButton::new(TO_ZERO, TO_ZERO_TIP).disabled_because(why));
    if set.clicked() { zeroing(volume) } else { Vec::new() }
}

/// What sets every channel of `volume` to 0 dB: the master gain, then each channel that stands apart from it. Windows
/// keeps the distance between the channels when the master gain moves.
fn zeroing(volume: &VolumeOwned) -> Vec<Act> {
    let Ok(gain) = Gain::try_new(0.0) else {
        return Vec::new();
    };
    let master = (volume.master != gain).then_some(Act::Gain { gain, channel: None });
    let apart = volume.channels.iter().zip(0_u16..).filter(|(level, _)| **level != volume.master);
    let channels = apart.map(|(_, at)| Act::Gain { gain, channel: Some(Index::new(at)) });
    master.into_iter().chain(channels).collect()
}

/// Whether the card is muted, and the button that changes it.
fn mute_row(ui: &mut Ui, card: &Card, why: Option<&str>) -> Option<Act> {
    let muted = card.state.mute?;
    row(ui, "Mute", |ui| {
        let (label, tip) = if muted {
            (UNMUTE, UNMUTE_TIP)
        } else {
            ("Mute", "Mutes the input in the device: it delivers silence.")
        };
        let clicked = ui.add(ActionButton::new(label, tip).disabled_because(why)).clicked();
        if muted {
            let word = toned(ui, Tone::Warn, "muted".into());
            Tip::new("Muted").text("The input delivers silence").show(word);
        }
        clicked.then_some(Act::Mute(!muted))
    })
}

/// What a mute or a gain does to a recording of the card of `view`, whose device has a `knob` or not: the worst first.
/// The gain matters only beside a knob: without one it is how the level is set. `off` tells that the input records.
pub(crate) fn trouble(view: &View, knob: Option<bool>, off: Option<&str>) -> Vec<Trouble> {
    let Some(card) = view.card() else {
        return Vec::new();
    };
    let silent = (card.state.mute == Some(true)).then(|| Trouble {
        tone: Tone::Crit,
        text: "Muted in the computer. A recording would be silent.".to_owned(),
        help: Some(Help {
            action: UNMUTE_ACTION,
            label: UNMUTE.to_owned(),
            tip: UNMUTE_TIP.to_owned(),
            off: None,
        }),
    });
    let volume = card.state.volume.as_ref().filter(|_| knob == Some(true));
    let moved = volume.and_then(off_zero).map(|gain| Trouble {
        tone: Tone::Warn,
        text: scaled(gain),
        help: Some(Help {
            action: ZERO_ACTION,
            label: TO_ZERO.to_owned(),
            tip: TO_ZERO_TIP.to_owned(),
            off: off.map(|_| SCALE.to_owned()),
        }),
    });
    silent.into_iter().chain(moved).collect()
}

/// What the click on `action` beside a line of [trouble] asks of the card of `view`; nothing for another's action, and for
/// the gain while `off` tells that the input records.
pub(crate) fn act(view: &View, action: &str, off: Option<&str>) -> Vec<Act> {
    let volume = view.card().and_then(|card| card.state.volume.as_ref());
    match action {
        UNMUTE_ACTION => vec![Act::Mute(false)],
        ZERO_ACTION if off.is_none() => volume.map(zeroing).unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// The gain of `volume` that is not 0 dB: the master's, else a channel's; `None` when all are at 0 dB.
fn off_zero(volume: &VolumeOwned) -> Option<Gain> {
    std::iter::once(&volume.master).chain(&volume.channels).find(|gain| gain.get() != 0.0).copied()
}

/// What `gain` in the computer does to a card whose level a knob sets.
fn scaled(gain: Gain) -> String {
    let by = words::gain(Gain::try_new(gain.get().abs()).unwrap_or(gain));
    if gain.get() < 0.0 {
        format!("Turned down in the computer by {by}. This only costs resolution.")
    } else {
        format!("Turned up in the computer by {by}. Loud sounds clip sooner.")
    }
}

/// `gain` as its row writes it: `+3.0 dB`.
fn shown(gain: Gain) -> String {
    format!("{} dB", with_sign(f64::from(gain.get())))
}

/// A `level` in decibels with one decimal and its sign.
fn with_sign(level: f64) -> String {
    let text = words::signed(level, 1);
    if level > 0.0 { format!("+{text}") } else { text }
}
