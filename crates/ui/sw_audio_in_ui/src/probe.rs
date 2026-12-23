//! The probe fold: what the device took when every format was asked of it, its periods, channels, gain stage, mute,
//! effects and clock, the endpoints sharing that clock, what the driver declares and what is known of the device;
//! "Probe again". A probe row picks its format.

use crate::look::{self, mono, row, toned};
use crate::view::{Asked, View};
use egui::{Grid, Response, RichText, Sense, Ui};
use eventfull_audio_in::{ClockOwned, DeclaredRange, Format, Rate, SampleKind, VolumeRange};
use sw_audio_in::words::{self, RateNote};
use sw_audio_in::{Act, Card, Phase};
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};

/// Width of the probe's table of formats, in points.
const TABLE_WIDTH: f32 = 330.0;

/// The probe fold of `card`; one line while it records or just stopped.
pub(crate) fn fold(ui: &mut Ui, view: &View, card: &Card, phase: Phase, asked: &mut Option<Asked>) {
    let probe = &card.probe;
    let mut summary = format!("{} formats taken of {} asked", probe.formats.len(), probe.asked.get());
    if let Some(probed) = &card.probed {
        summary = format!("{summary} · {}", words::probed(probed));
    }
    if view.card().is_none() {
        summary = format!("kept: {summary}");
    }
    let live = matches!(phase, Phase::Recording | Phase::Stopped);
    let header = |ui: &mut Ui| {
        look::title(
            ui,
            "Probe",
            &summary,
            "What the device took when each format was asked of it, and what it offers besides",
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if again(ui, view, phase) {
                *asked = Some(Asked::Act(Act::Probe));
            }
        });
    };
    let mut picked = None;
    look::fold(ui, "probe", live || view.card().is_none(), header, |ui| {
        if view.card().is_none() {
            ui.multiply_opacity(look::KEPT_OPACITY);
        }
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(TABLE_WIDTH);
                picked = formats(ui, view, card, phase);
            });
            ui.add_space(Tokens::of_ui(ui).space.m);
            ui.vertical(|ui| {
                ui.set_max_width(ui.available_width());
                offers(ui, card);
            });
        });
        declared(ui, card);
        quirks(ui, card);
    });
    if let Some(format) = picked {
        *asked = Some(Asked::Act(Act::Format(Some(format))));
    }
}

/// "Probe again", or the probe that runs and how long it has; whether it was clicked.
fn again(ui: &mut Ui, view: &View, phase: Phase) -> bool {
    if let Some(seconds) = view.probing {
        Tip::new("Probing")
            .text("Every format is asked of the device, one by one; the card's API tells no progress, only when it is done")
            .show(ui.label(format!("probing, {seconds:.0} s")));
        ui.spinner();
        return false;
    }
    let why = if view.card().is_none() {
        Some("A probe asks the device: it is not connected")
    } else if phase == Phase::Recording {
        Some("A probe opens the device, which the recording holds: Stop first")
    } else if view.waiting.is_some() {
        Some("A request waits for its answer")
    } else {
        None
    };
    let button = ActionButton::new("Probe again", "Asks the device every format again and keeps what it takes").disabled_because(why);
    let clicked = ui.add(button);
    look::name(&clicked, egui::WidgetType::Button, "Probe again");
    clicked.clicked()
}

/// The formats the device took, a row each, the recording's own marked; the one clicked, if the card takes a pick.
fn formats(ui: &mut Ui, view: &View, card: &Card, phase: Phase) -> Option<Format> {
    let t = Tokens::of_ui(ui);
    let can_pick = view.card().is_some() && phase != Phase::Recording && view.probing.is_none();
    let mut picked = None;
    Grid::new("audio-input-formats").num_columns(3).spacing([t.space.m, t.space.xs]).show(ui, |ui| {
        ui.muted_label("Rate");
        ui.muted_label("Format the device took");
        ui.end_row();
        for format in &card.probe.formats {
            let chosen = card.format == Some(*format);
            let behind = ui.painter().add(egui::Shape::Noop);
            let rate = ui.label(mono(words::rate(format.rate)));
            let shape = ui.label(mono(words::shape(format)));
            let note = rate_note(ui, card, format.rate);
            let rect = rate.rect.union(shape.rect).union(note.rect);
            if chosen {
                let fill = egui::epaint::RectShape::filled(rect.expand(t.space.xs / 2.0), t.radius.s, t.colors.selection);
                ui.painter().set(behind, fill);
            }
            let id = ui.id().with(("format-row", format.rate.get(), format.channels.get()));
            let row = ui.interact(rect, id, if can_pick { Sense::click() } else { Sense::hover() });
            look::name(&row, egui::WidgetType::SelectableLabel, &format!("Format {}", words::format(format)));
            let about = if chosen {
                "The format the recording asks for"
            } else {
                "Pick this format for the recording"
            };
            if Tip::new(words::format(format)).text(about).show(row).clicked() && !chosen {
                picked = Some(*format);
            }
            ui.end_row();
        }
    });
    if card.probe.formats.is_empty() {
        ui.muted_label("The device took no format it was asked: probe again once it is free.");
    }
    picked
}

/// What the card's output says of `rate`, in its tone; an empty label when it says nothing.
fn rate_note(ui: &mut Ui, card: &Card, rate: Rate) -> Response {
    match words::rate_note(card, rate) {
        Some(RateNote::OutputsRate) => toned(ui, Tone::Good, RichText::new(RateNote::OutputsRate.word()).small()),
        Some(RateNote::MayBeRefused) => toned(ui, Tone::Warn, RichText::new(RateNote::MayBeRefused.word()).small()),
        None => ui.label(""),
    }
}

/// What the device offers besides its formats: periods, channels, gain stage, mute, effects, clock, the endpoints
/// sharing its clock.
fn offers(ui: &mut Ui, card: &Card) {
    let probe = &card.probe;
    row(ui, "Periods", |ui| {
        ui.label(format!(
            "{} default · {} shortest",
            words::millis(probe.periods.default),
            words::millis(probe.periods.min)
        ))
    });
    row(ui, "Channels", |ui| {
        let channels = probe.formats.first().or(probe.device_format.as_ref()).map_or(0, |format| format.channels.get());
        if probe.channel_names.is_empty() {
            ui.label(channels.to_string());
            ui.muted_label("no names from the driver");
        } else {
            ui.label(format!("{channels} · {}", probe.channel_names.join(", ")));
        }
    });
    row(ui, "Gain stage", |ui| gain_stage(ui, probe.controls.volume.as_ref()));
    row(ui, "Mute", |ui| ui.label(if probe.controls.mute { "in the device" } else { "none" }));
    row(ui, "Effects", |ui| effects(ui, card));
    row(ui, "Clock", |ui| clock(ui, &probe.clock));
    row(ui, "Shares clock", |ui| {
        ui.vertical(|ui| {
            if card.state.same_device.is_empty() {
                ui.muted_label("no other endpoint of the device");
            }
            for other in &card.state.same_device {
                ui.label(other.name.as_str());
                let said = RichText::new(other.to_string()).small();
                if other.sessions.is_empty() {
                    ui.label(said.color(Tokens::of_ui(ui).colors.text_muted));
                } else {
                    toned(ui, Tone::Warn, said);
                }
            }
        });
    });
}

/// The effects bound to the endpoint, folded.
fn effects(ui: &mut Ui, card: &Card) {
    let effects = &card.probe.effects;
    if effects.properties.is_empty() {
        ui.label("none bound");
        return;
    }
    let off = match effects.off {
        Some(true) => ", turned off",
        Some(false) | None => "",
    };
    let title = format!("{} bound, shared streams only{off}", effects.properties.len());
    egui::CollapsingHeader::new(title)
        .id_salt("audio-input-effects")
        .default_open(false)
        .show(ui, |ui| {
            for effect in &effects.properties {
                ui.label(format!("{}: {}", effect.property, effect.value));
            }
        });
}

/// What the driver declares and what shared use runs at.
fn declared(ui: &mut Ui, card: &Card) {
    let probe = &card.probe;
    for range in &probe.declared {
        ui.small(format!("Driver declares {}: a bound, not a promise.", range_words(range)));
    }
    let shared = |format: Option<Format>| format.map_or_else(|| "unknown".to_owned(), |format| words::format(&format));
    ui.small(format!(
        "Shared use, not this backend: device format {}, mix {}.",
        shared(probe.device_format),
        shared(probe.mix_format)
    ));
}

/// A declared range in words: `up to 2 ch, 24 bits, 44 100 to 192 000 Hz, int`.
fn range_words(range: &DeclaredRange) -> String {
    let bits = if range.bits_min == range.bits_max {
        format!("{} bits", range.bits_max.get())
    } else {
        format!("{} to {} bits", range.bits_min.get(), range.bits_max.get())
    };
    let kind = match range.kind {
        Some(SampleKind::Int) => ", int",
        Some(SampleKind::Float) => ", float",
        Some(SampleKind::Unknown(_)) | None => "",
    };
    format!(
        "up to {} ch, {bits}, {} to {}{kind}",
        range.channels_max.get(),
        words::rate(range.rate_min),
        words::rate(range.rate_max)
    )
}

/// What is known of the device and driver from earlier checks, folded.
fn quirks(ui: &mut Ui, card: &Card) {
    let quirks = &card.probe.quirks;
    let Some(first) = quirks.first() else {
        return;
    };
    let title = format!("Known for {} ({})", first.usb, quirks.len());
    egui::CollapsingHeader::new(title).id_salt("audio-input-quirks").default_open(false).show(ui, |ui| {
        for quirk in quirks {
            let on = quirk.driver_version.as_deref().map_or_else(String::new, |version| format!("on {version}, "));
            ui.small(format!("{on}{}", quirk.what));
        }
    });
}

/// The device's gain stage: its range and steps, and whether the device or the system scales.
fn gain_stage(ui: &mut Ui, volume: Option<&VolumeRange>) {
    let Some(range) = volume else {
        ui.muted_label("none");
        return;
    };
    let step = words::gain(range.step);
    ui.label(format!(
        "{} to {}, {step} steps, {} ch",
        words::gain(range.min),
        words::gain(range.max),
        range.channels.get()
    ));
    ui.muted_label(if range.hardware { "device" } else { "system, in software" });
}

/// The device's clock source and whether it is locked.
fn clock(ui: &mut Ui, clock: &ClockOwned) {
    match clock {
        ClockOwned::Unreadable { why } => {
            ui.label("unreadable");
            ui.muted_label(why.as_str());
        }
        ClockOwned::Source { name, locked } => {
            ui.label(name.as_str());
            ui.muted_label(match locked {
                Some(true) => "locked",
                Some(false) => "not locked",
                None => "the device does not say whether it is locked",
            });
        }
        ClockOwned::Unknown(_) => {
            ui.muted_label("of a newer wire revision");
        }
    }
}
