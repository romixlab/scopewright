//! One input of the list: its tick and name, its state in a word, its round button, its rate and bits, its level, the
//! length and size of its recording, and what is open under it.

use crate::drawn::Drawn;
use crate::header::BUSY;
use crate::model::{Ask, Key};
use crate::{list, meter, setup, trouble, verdict};
use egui::{Label, RichText, Sides, Ui, WidgetInfo, WidgetType};
use std::time::Duration;
use sw_api::sw_api_types::SessionSpan;
use sw_api::sw_session_api::{InputFormat, InputInfoOwned, InputRecording, InputState, RecordBlock, SourceInfoOwned, SourceKind};
use ve_theme::icons::ph;
use ve_theme::props::Checkbox;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::Count;
use ww_si::exact_units::format::{Digits, Format};
use ww_si::exact_units::units::{Byte, Hertz};
use ww_si::exact_units::{Fraction, Unit as _};
use ww_si::prefix::Nano;

/// Why an input that another program did not give up does not record.
const HELD: &str = "Another program holds the input and does not share it: close the input there";
/// Why an input whose stream takes arguments does not record.
const ARGUMENTS: &str = "The stream opens only with arguments; open it from the device's API view instead";
/// Why an input of a device without a stable wire version does not record.
const WIRE_LINE: &str = "The device's API has no stable wire version, so its items could not be read back later: update its firmware";
/// Why an input does not record for a reason of a later version.
const NEWER: &str = "A newer Scopewright knows why this input cannot be recorded";

/// The digits of a size: three say enough, and the text keeps its width.
const SIZE_DIGITS: u8 = 3;
/// Bytes from which a size takes a prefix.
const KILO: Count<Byte, u64> = Count::new(1_000);
/// Millihertz in a hertz: a rate comes in millihertz.
const MILLIS_PER_UNIT: u128 = 1_000;
/// A minute, and below it an hour: the steps of the time that fits.
const MINUTE: Duration = Duration::from_secs(60);
/// An hour.
const HOUR: Duration = Duration::from_secs(3_600);
/// Between two facts of one line.
const BETWEEN: &str = " · ";

/// Where an input stands, as the row says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    Live,
    Recording,
    Quiet,
    /// Another program uses it: a recording takes it over, listening leaves it alone.
    InUse,
    /// The program that uses it did not give it up.
    Held,
    Waiting,
    Absent,
}

impl Standing {
    /// Its glyph, its word, what the word means, and its tone.
    fn words(self) -> (&'static str, &'static str, &'static str, Tone) {
        match self {
            Self::Live => (ph::PULSE, "live", "The level is measured, nothing is saved.", Tone::Good),
            Self::Recording => (ph::RECORD, "recording", "Samples are being saved.", Tone::Crit),
            Self::Quiet => (ph::EAR_SLASH, "not listening", "The level is not measured now.", Tone::Neutral),
            Self::InUse => (
                ph::EAR_SLASH,
                "not listening",
                "Another program uses the input, so its level is left alone. Recording takes it over.",
                Tone::Neutral,
            ),
            Self::Held => (ph::LOCK, "held", "Another program has the input.", Tone::Warn),
            Self::Waiting => (
                ph::HOURGLASS,
                "waiting for it",
                "It recorded as its device went, and goes on once the device is back.",
                Tone::Warn,
            ),
            Self::Absent => (ph::PLUGS, "not connected", "The computer does not see it.", Tone::Neutral),
        }
    }

    /// Whether its level can be shown.
    fn has_level(self) -> bool {
        matches!(self, Self::Live | Self::Recording | Self::Quiet)
    }
}

/// Draws `source` with everything that belongs to it; what the person asked for.
pub(crate) fn row(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let key = Key::of(&source.source);
    let is_setting = !list::is_input(drawn.shown, source);
    let mut ask = first_line(ui, drawn, source);
    if !is_setting {
        second_line(ui, drawn, source);
        if standing(drawn, source).has_level() {
            ask = ask.or(meter::meter(ui, drawn, source, meter::Size::Row));
            verdict::verdict(ui, drawn, source);
        }
    }
    recorded(ui, drawn, source);
    ask = ask.or(trouble::trouble(ui, drawn, source));
    if !is_setting && drawn.view.set_up.contains(&key) && !drawn.view.wide.beside() {
        ask = ask.or(setup::set_up(ui, drawn, source));
    }
    ui.add_space(Tokens::of_ui(ui).space.s);
    ask
}

/// Draws what the row of `source` says of it without its name, its tick and its buttons: its state in a word, its
/// rate and bits, its tracks, and the length and size of its recording.
pub(crate) fn summary(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) {
    ui.horizontal_wrapped(|ui| {
        state(ui, standing(drawn, source));
        format_facts(ui, drawn, source);
    });
    recorded(ui, drawn, source);
}

/// Why `source` cannot start to record now; `None` when it can, and while it records.
pub(crate) fn why_not(drawn: &Drawn<'_>, source: &SourceInfoOwned) -> Option<String> {
    match source.blocked {
        Some(RecordBlock::Arguments) => return Some(ARGUMENTS.to_owned()),
        Some(RecordBlock::WireLine) => return Some(WIRE_LINE.to_owned()),
        Some(RecordBlock::Unknown(_)) => return Some(NEWER.to_owned()),
        None => {}
    }
    match standing(drawn, source) {
        Standing::Absent => Some(format!("{} is not connected: it records once it is back", device(drawn, source))),
        Standing::Waiting => Some(format!("{} is not connected: its recording goes on once it is back", device(drawn, source))),
        Standing::Held => Some(HELD.to_owned()),
        Standing::InUse | Standing::Live | Standing::Recording | Standing::Quiet => None,
    }
}

/// `bytes` as a person reads a size: `999 B`, `134 MB`.
pub(crate) fn size(bytes: Count<Byte, u64>) -> String {
    if bytes < KILO {
        return format!("{} B", bytes.get());
    }
    Format::new().digits(Digits::significant(SIZE_DIGITS)).value(bytes.get(), &Byte::EXPR).to_string()
}

/// The name of the device of `source`: the person's own, else its role.
fn device<'a>(drawn: &Drawn<'a>, source: &'a SourceInfoOwned) -> &'a str {
    let role = source.source.role.0.as_str();
    drawn.shown.label(role).unwrap_or(role)
}

/// Where `source` stands: as its last reading says, unless the session knows better.
fn standing(drawn: &Drawn<'_>, source: &SourceInfoOwned) -> Standing {
    let info = drawn.shown.input(&source.source).map(|info| info.state);
    if info == Some(InputState::Waiting) {
        return Standing::Waiting;
    }
    if drawn.shown.records(&source.source) {
        return Standing::Recording;
    }
    if info == Some(InputState::Absent) || (info.is_none() && !source.live) {
        return Standing::Absent;
    }
    let heard = drawn
        .view
        .heard
        .get(&Key::of(&source.source))
        .and_then(verdict::Heard::last)
        .map(|heard| heard.state);
    match heard.or(info) {
        // it stopped, and the next reading has not come
        Some(InputState::Listening | InputState::Recording) => Standing::Live,
        Some(InputState::Held) if drawn.view.take_over.contains(&Key::of(&source.source)) => Standing::Held,
        Some(InputState::Held) => Standing::InUse,
        Some(InputState::Waiting) => Standing::Waiting,
        Some(InputState::Absent) => Standing::Absent,
        Some(InputState::Closed | InputState::Unknown(_)) | None => Standing::Quiet,
    }
}

/// The tick and the name; at the right the state and the round button. A single input has neither tick nor button.
fn first_line(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let is_alone = list::only_input(drawn.shown).is_some_and(|only| only.source == source.source);
    let stands = standing(drawn, source);
    // a setting is not measured: it has a word only while it records or is away
    let has_word = list::is_input(drawn.shown, source) || matches!(stands, Standing::Recording | Standing::Absent);
    let why = why_not(drawn, source);
    let is_recorded = drawn.shown.records(&source.source);
    let is_busy = drawn.busy;
    let ((), ask) = Sides::new().shrink_left().show(
        ui,
        |ui| {
            if !is_alone {
                tick(ui, drawn, source, why.as_deref());
            }
            name(ui, drawn, source);
        },
        |ui| {
            let ask = if is_alone {
                None
            } else if is_recorded {
                round_stop(ui, source, is_busy)
            } else {
                round_record(ui, source, if is_busy { Some(BUSY) } else { why.as_deref() })
            };
            if has_word {
                state(ui, stands);
            }
            ask
        },
    );
    ask
}

/// The tick of `source`. One that is on can always be taken off, whatever `why` says.
fn tick(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned, why: Option<&str>) {
    let key = Key::of(&source.source);
    let mut on = drawn.view.ticked.contains(&key);
    let tooltip = if on {
        "The Record button above starts this input. Click to leave it out."
    } else {
        "Click to start this input with the Record button above."
    };
    let off = why.filter(|_| !on);
    let is_enabled = off.is_none();
    let response = ui.add(Checkbox::new(&mut on, "").tooltip(tooltip).disabled_because(off));
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, is_enabled, on, source.name.as_str()));
    if response.changed() {
        if on {
            drawn.view.ticked.insert(key);
        } else {
            drawn.view.ticked.remove(&key);
        }
    }
}

/// The name, cut where the state begins; the card has it whole, with its device and its kind.
fn name(ui: &mut Ui, drawn: &Drawn<'_>, source: &SourceInfoOwned) {
    let kind = match source.kind {
        SourceKind::Port => "A bus or port of the device",
        SourceKind::Meter => "A measurement of the device",
        SourceKind::Decoded => "The output of a decoder",
        SourceKind::Tape => "A track of a tape whose device is not connected",
        SourceKind::Property => "A property of the device: its value holds until the next",
        SourceKind::Unknown(_) => "A kind of source a newer Scopewright knows",
    };
    let label = ui.add(Label::new(source.name.as_str()).truncate().show_tooltip_when_elided(false));
    Tip::new(source.name.as_str())
        .text(kind)
        .foot(Some(format!("Device: {}", device(drawn, source))))
        .show(label);
}

/// The state: its glyph and its word.
fn state(ui: &mut Ui, stands: Standing) {
    let (glyph, word, meaning, tone) = stands.words();
    let ink = tone.ink(&Tokens::of_ui(ui));
    let label = ui.label(RichText::new(format!("{glyph} {word}")).color(ink));
    label.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, word));
    Tip::new(word).text(meaning).show(label);
}

/// The round button that starts `source` alone.
fn round_record(ui: &mut Ui, source: &SourceInfoOwned, why: Option<&str>) -> Option<Ask> {
    let name = source.name.as_str();
    let tip = format!("Records {name} alone, now. Others are not touched.");
    let button = ActionButton::icon(ph::RECORD, format!("Record {name}"), tip).tone(Tone::Crit).disabled_because(why);
    ui.add(button).clicked().then(|| Ask::Record(vec![source.source.clone()]))
}

/// The round button that stops `source` alone.
fn round_stop(ui: &mut Ui, source: &SourceInfoOwned, is_busy: bool) -> Option<Ask> {
    let name = source.name.as_str();
    let tip = format!("Stops {name}. Others go on.");
    let button = ActionButton::icon(ph::STOP, format!("Stop {name}"), tip).disabled_because(is_busy.then_some(BUSY));
    ui.add(button).clicked().then(|| Ask::Stop(Some(vec![source.source.clone()])))
}

/// The rate and bits, the tracks and the time that fits, then the button that opens Set up.
fn second_line(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) {
    ui.horizontal_wrapped(|ui| {
        format_facts(ui, drawn, source);
        if !drawn.view.wide.beside() {
            set_up_button(ui, drawn, source);
        }
    });
}

/// Opens and closes Set up of `source`.
fn set_up_button(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) {
    let key = Key::of(&source.source);
    let is_open = drawn.view.set_up.contains(&key);
    let caret = if is_open { ph::CARET_DOWN } else { ph::CARET_RIGHT };
    let name = format!("Set up {}", source.name.as_str());
    let tip = "Tracks, quality, how the device is set, and technical details.";
    if ui.add(ActionButton::icon(format!("{caret} Set up"), name, tip)).clicked() {
        if is_open {
            drawn.view.set_up.remove(&key);
        } else {
            drawn.view.set_up.insert(key);
        }
    }
}

/// `48 kHz · 24-bit`, `ch 1 2 · one track`, `62 h fit`: each where it is known.
fn format_facts(ui: &mut Ui, drawn: &Drawn<'_>, source: &SourceInfoOwned) {
    let info = drawn.shown.input(&source.source);
    if let Some(text) = info.and_then(|info| info.format.as_ref()).and_then(format_text) {
        Tip::new("Rate and bits")
            .text("Samples a second and the bits of each, as the next recording saves them. Set up changes them.")
            .show(ui.muted_label(text));
    }
    if let Some(takes) = &source.takes {
        Tip::new("Tracks")
            .text("The channels it records and how they lie on tracks. Set up changes them.")
            .show(ui.muted_label(sw_panels::take_layout_summary(takes)));
    }
    if let Some(time) = info.and_then(|info| fits(drawn, info)) {
        Tip::new("Time that fits")
            .text("How long this input alone can record until the disk is full.")
            .show(ui.muted_label(format!("{time} fit")));
    }
}

/// The rate, and the bits where the input has a choice of them; `None` for a rate past what can be written.
fn format_text(format: &InputFormat) -> Option<String> {
    let rate = Fraction::checked_new(i128::from(format.rate.get()), MILLIS_PER_UNIT)?;
    let rate = Format::new().digits(Digits::All).value(rate, &Hertz::EXPR).to_string();
    Some(match format.bits {
        Some(bits) => format!("{rate}{BETWEEN}{}-bit", bits.get()),
        None => rate,
    })
}

/// How long the disk lasts for the input of `info` alone; `None` where its size or the space is not known.
fn fits(drawn: &Drawn<'_>, info: &InputInfoOwned) -> Option<String> {
    let seconds = drawn.shown.disk_left?.get().checked_div(info.second?.get())?;
    let time = Duration::from_secs(seconds);
    Some(if time >= HOUR {
        format!("{} h", time.as_secs() / HOUR.as_secs())
    } else {
        format!("{} min", time.as_secs() / MINUTE.as_secs())
    })
}

/// The length and size of the recording that runs, or of the last one; nothing before the first.
fn recorded(ui: &mut Ui, drawn: &Drawn<'_>, source: &SourceInfoOwned) {
    let heard = drawn.view.heard.get(&Key::of(&source.source)).and_then(verdict::Heard::last);
    let told = drawn.shown.input(&source.source).and_then(|info| info.recording);
    let Some(recording) = later(heard.and_then(|heard| heard.recording), told) else {
        return;
    };
    let is_running = drawn.shown.records(&source.source);
    ui.horizontal(|ui| {
        let number = recording.number.get();
        Tip::new(format!("Recording {number}"))
            .text("How long it is, in minutes and seconds.")
            .show(ui.monospace(length(recording.length)));
        Tip::new("Size")
            .text("What the recording takes in the project.")
            .show(ui.monospace(size(recording.stored)));
        if !is_running {
            Tip::new("Saved").text("The recording is in the project.").show(ui.muted_label("saved"));
        }
    });
}

/// The further one of what a reading and the list tell of the same input: the higher number, then the longer.
fn later(heard: Option<InputRecording>, told: Option<InputRecording>) -> Option<InputRecording> {
    let place = |recording: &InputRecording| (recording.number.get(), recording.length.get());
    heard.into_iter().chain(told).max_by_key(place)
}

/// `length` as minutes and seconds: "1:15".
fn length(length: SessionSpan) -> String {
    let span = length.to::<Nano, u64>().map_or(Duration::ZERO, Duration::from);
    ve_basics::countdown(0, i64::try_from(span.as_secs()).unwrap_or(i64::MAX))
}
