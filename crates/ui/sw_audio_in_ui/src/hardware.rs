//! "On the device itself": how the person set an input on the hardware, which the computer cannot read, and how the
//! card packs its samples.
//!
//! What is said here goes into each recording. A click counts at once, a typed value when its field is left. What was
//! being typed when the controls went off is kept in its field and counts once they are on again.

use crate::look::{self, row};
use crate::view::Form;
use egui::{Checkbox, DragValue, TextEdit, Ui, WidgetType};
use eventfull_audio_in::{CHANNEL_NOTE_MAX, ChannelSetupOwned, Format, Gain, InputKind, SetupOwned};
use sw_audio_in::{Act, Card};
use ve_theme::segments::{Segment, Segments};
use ve_theme::{Tip, UiExt as _};

/// Most channels drawn at once; the rest are under a fold.
const CHANNELS_SHOWN_MAX: usize = 4;
/// Narrowest the note field gets, in points; it fills the rest of its row.
const NOTE_WIDTH: f32 = 140.0;
/// What the note field says while it is empty.
const NOTE_HINT: &str = "Knob position, sensor, place";
/// The label of the pad switch.
const PAD: &str = "Pad";
/// What a second click on a picked state does.
const AGAIN: &str = "Click it again for: not given.";

/// The input kinds a person picks from, each with its label.
const KINDS: [(InputKind, &str); 3] = [
    (InputKind::Mic, "Mic"),
    (InputKind::Line, "Line"),
    (InputKind::Instrument, "Instrument"),
];

/// What a change to a channel came to.
#[derive(Clone, Copy, Default)]
struct Edit {
    /// A value is done: clicked, or its field left.
    commit: bool,
    /// A field is being typed in.
    typing: bool,
}

/// What is told of an input's knob.
#[derive(Clone, Copy)]
pub(crate) struct Knob<'a> {
    /// Whether the device has one; `None` when nobody knows.
    pub(crate) has: Option<bool>,
    /// Why nothing changes now; `None` when it can.
    pub(crate) off: Option<&'a str>,
}

/// How the card packs the samples of the format it is set to; nothing while none is set.
pub(crate) fn container(ui: &mut Ui, card: &Card) {
    let Some(format) = card.format.or(card.probe.device_format) else {
        return;
    };
    let (valid, container, mask) = (format.valid.get(), format.container.get(), format.mask.bits);
    let line = ui.muted_label(format!("{valid} bits in {container}, channel mask {mask:#x}"));
    Tip::new("Bits as the card sends them")
        .text(format!(
            "Each sample has {valid} valid bits in a container of {container} bits. The channel mask {mask:#x} says which speaker positions the channels stand for."
        ))
        .show(line);
}

/// Draws the knob and each channel's input kind, +48 V, pad and note of `card`, edited in `form`; the set-up to keep
/// once an edit is done. A click on whether the device has a knob goes to `told`.
pub(crate) fn hardware(ui: &mut Ui, card: &Card, (form, told): (&mut Form, &mut Option<bool>), knob: Knob<'_>) -> Option<Act> {
    ui.horizontal(|ui| {
        Tip::new("On the device itself")
            .text("How the switches and knobs on the device stand. The app cannot read them: set them as they are.")
            .show(ui.label("On the device itself"));
        Tip::new("Kept with the recording")
            .text("Each recording keeps what stands here as it starts. Stop first to change it: the next one keeps the change.")
            .show(ui.small("kept with the recording"));
    });
    let mut edit = Edit::default();
    if let Some(picked) = has_knob(ui, knob) {
        *told = if *told == Some(picked) { None } else { Some(picked) };
        edit.commit = *told == Some(false) && without_knob(form);
    }
    let names = channel_names(card);
    if names.is_empty() {
        ui.muted_label("The card names no channels: pick a rate first.");
        return None;
    }
    form.setup = padded(&form.setup, names.len());
    let made = channels(ui, form, &names, knob);
    (edit.commit, edit.typing) = (edit.commit | made.commit, made.typing);
    if knob.off.is_some() {
        // A field that goes off loses the focus, which is no word of the person.
        form.editing |= edit.typing;
        return None;
    }
    let left = form.editing && !edit.typing;
    form.editing = edit.typing;
    let kept = padded(form.sent.as_ref().unwrap_or(&card.setup), names.len());
    ((edit.commit || left) && form.setup != kept).then(|| {
        form.sent = Some(form.setup.clone());
        Act::Setup(form.setup.clone())
    })
}

/// Draws how the input of each channel of `names` stands, past [CHANNELS_SHOWN_MAX] under a fold; what was edited.
fn channels(ui: &mut Ui, form: &mut Form, names: &[String], knob: Knob<'_>) -> Edit {
    let mut edit = Edit::default();
    let alone = names.len() == 1;
    let mut rows = form.setup.channels.iter_mut().zip(names).enumerate();
    let mut draw = |ui: &mut Ui, (index, (setup, driver)): (usize, (&mut ChannelSetupOwned, &String))| {
        let title = if alone {
            "Input".to_owned()
        } else {
            format!("Channel {}", index + 1)
        };
        let one = ui.push_id(("sound-channel", index), |ui| channel(ui, (&title, driver), setup, knob)).inner;
        edit.commit |= one.commit;
        edit.typing |= one.typing;
    };
    for each in rows.by_ref().take(CHANNELS_SHOWN_MAX) {
        draw(ui, each);
    }
    if names.len() > CHANNELS_SHOWN_MAX {
        let more = format!("Channels {} to {}", CHANNELS_SHOWN_MAX + 1, names.len());
        let (header, _) = ve_basics::fold_rest(ui, "sound-channels", more, |ui| rows.for_each(|each| draw(ui, each)));
        Tip::new("More channels").text("Click to show how their inputs are set").show(header);
    }
    edit
}

/// Forgets in `form` where the knobs of a device without one stand; whether it held any.
fn without_knob(form: &mut Form) -> bool {
    form.setup.channels.iter_mut().filter_map(|channel| channel.gain.take()).count() > 0
}

/// Whether the device has a gain knob; the answer clicked.
fn has_knob(ui: &mut Ui, knob: Knob<'_>) -> Option<bool> {
    row(ui, "Knob", |ui| {
        let tip = "Whether a gain knob on the device sets the level. The app cannot detect one. \
                   Click your answer again to take it back.";
        let items = [(true, "Has a knob"), (false, "No knob")];
        let segments = items.map(|(has, label)| (Some(has), Segment::text(label, tip).off_because(knob.off)));
        clicked(ui, Segments::new("sound-has-knob"), &knob.has, segments).flatten()
    })
}

/// The rows of one channel, titled `title`, which the driver names `driver`.
fn channel(ui: &mut Ui, (title, driver): (&str, &str), setup: &mut ChannelSetupOwned, knob: Knob<'_>) -> Edit {
    let before = (setup.input, setup.phantom, setup.pad);
    row(ui, title, |ui| {
        input_kind(ui, title, &mut setup.input, knob.off);
        let phantom = [
            (true, "On", "Phantom power is on: a measurement microphone needs it."),
            (false, "Off", "Phantom power is off."),
        ];
        either(ui, (title, "+48 V"), &mut setup.phantom, phantom, knob.off);
        let pad = [
            (true, "In", "The PAD switch on the device is in: it turns the input down. The app cannot read it."),
            (false, "Out", "The PAD switch on the device is out. The app cannot read it."),
        ];
        either(ui, (title, PAD), &mut setup.pad, pad, knob.off);
        if !driver.is_empty() {
            Tip::new(title).text("The channel's name in the driver").show(ui.muted_label(driver));
        }
    });
    let level = if knob.has == Some(false) {
        Edit::default()
    } else {
        knob_level(ui, title, &mut setup.gain, knob.off)
    };
    let note = note(ui, title, &mut setup.note, knob.off);
    let clicked = before != (setup.input, setup.phantom, setup.pad);
    Edit {
        commit: clicked || level.commit || note.commit,
        typing: level.typing || note.typing,
    }
}

/// What the switch of the channel `title` stands at.
fn input_kind(ui: &mut Ui, title: &str, kind: &mut InputKind, off: Option<&str>) {
    let items = KINDS.map(|(each, label)| {
        let stands = label.to_lowercase();
        let tip = format!("The switch on the device stands at {stands}. The app cannot read it: set it as it is. {AGAIN}");
        (each, Segment::text(label, tip).named(format!("{title}: {label}")).off_because(off))
    });
    if let Some(picked) = clicked(ui, Segments::new("sound-input-kind"), kind, items) {
        *kind = if picked == *kind { InputKind::NotGiven } else { picked };
    }
}

/// A switch `label` of the channel `title` that stands one way or the other, or was not given.
fn either(ui: &mut Ui, (title, label): (&str, &str), value: &mut Option<bool>, states: [(bool, &str, &str); 2], off: Option<&str>) {
    let about = if label == PAD {
        "A switch on the device that turns a loud input down."
    } else {
        "Phantom power: 48 V on the input's cable, which a condenser microphone needs."
    };
    Tip::new(label).text(about).show(ui.label(label));
    let items = states.map(|(state, text, tip)| {
        let segment = Segment::text(text, format!("{tip} {AGAIN}")).named(format!("{title}: {label} {text}"));
        (Some(state), segment.off_because(off))
    });
    if let Some(picked) = clicked(ui, Segments::new(("sound-switch", label)), value, items) {
        *value = if picked == *value { None } else { picked };
    }
}

/// Draws `items` as one choice of `control`, at `now`; the one clicked, also when it is on already, which
/// [`Segments::choice`] tells of no pick for.
fn clicked<K: Clone + PartialEq, const N: usize>(ui: &mut Ui, control: Segments<K>, now: &K, items: [(K, Segment); N]) -> Option<K> {
    let out = control.choice(now, items).show(ui);
    let again = out.segment(now).is_some_and(|segment| segment.clicked());
    out.picked.or_else(|| again.then(|| now.clone()))
}

/// Where the knob of the channel `title` stands, for a person who knows it in decibels.
fn knob_level(ui: &mut Ui, title: &str, gain: &mut Option<Gain>, off: Option<&str>) -> Edit {
    row(ui, "Knob at", |ui| {
        let mut known = gain.is_some();
        let check = ui.add_enabled(off.is_none(), Checkbox::without_text(&mut known));
        look::name(&check, WidgetType::Checkbox, &format!("{title}: knob known in dB"));
        let tip = Tip::new("Knob known").text("Whether you know the knob's gain in decibels (dB). Else write its position in the note.");
        let check = tip.off_because(off).show(check);
        let mut level = gain.map_or(0.0, |gain| gain.get());
        let drag = ui.add_enabled(known && off.is_none(), DragValue::new(&mut level).suffix(" dB").speed(0.5));
        look::name(&drag, WidgetType::DragValue, &format!("{title}: knob, dB"));
        let why = off.or((!known).then_some("the gain is not known. Tick the box first."));
        let drag = Tip::new("Knob").text("The gain the knob stands at, in decibels (dB)").off_because(why).show(drag);
        *gain = if known { Gain::try_new(level).ok().or(*gain) } else { None };
        Edit {
            commit: check.changed() || drag.drag_stopped() || drag.lost_focus(),
            typing: drag.dragged() || drag.has_focus(),
        }
    })
}

/// The person's note of the channel `title`.
fn note(ui: &mut Ui, title: &str, text: &mut String, off: Option<&str>) -> Edit {
    row(ui, "Note", |ui| {
        let field = TextEdit::singleline(text)
            .desired_width(ui.available_width().max(NOTE_WIDTH))
            .char_limit(CHANNEL_NOTE_MAX)
            .hint_text(NOTE_HINT);
        let field = ui.add_enabled(off.is_none(), field);
        look::name(&field, WidgetType::TextEdit, &format!("{title}: note"));
        let about =
            format!("A note of your own, at most {CHANNEL_NOTE_MAX} bytes. The app cannot read the knob, so write where it stands.");
        let field = Tip::new("Note").text(about).off_because(off).show(field);
        // The field's limit counts characters, the card's counts bytes.
        while text.len() > CHANNEL_NOTE_MAX {
            text.pop();
        }
        Edit { commit: field.lost_focus(), typing: field.has_focus() }
    })
}

/// The name of each channel of the format `card` is set to, or runs at; empty where the driver gives none.
fn channel_names(card: &Card) -> Vec<String> {
    let format: Option<Format> = card.format.or(card.probe.device_format);
    let channels = format.map_or(card.probe.channel_names.len(), |format| usize::from(format.channels.get()));
    (0..channels).map(|at| card.probe.channel_names.get(at).cloned().unwrap_or_default()).collect()
}

/// `setup` with an empty entry for each channel up to `channels`.
fn padded(setup: &SetupOwned, channels: usize) -> SetupOwned {
    let mut padded = setup.clone();
    if padded.channels.len() < channels {
        padded.channels.resize_with(channels, ChannelSetupOwned::default);
    }
    padded
}
