//! One input of the list: its tick and name, its state in a word, its round button, its rate and bits, its level, the
//! length and size of its recording, and what is open under it.

use crate::drawn::{BUSY, Drawn, STOPS};
use crate::model::{Ask, Key};
use crate::parts::{Input, PicturePlace};
use crate::{delay, inputs, lanes, meter, preview, setup, trouble, verdict, wide};
use egui::{Label, RichText, Role, Sides, Ui, WidgetInfo};
use sw_api::sw_api_types::SessionSpan;
use sw_api::sw_session_api::{InputFormat, InputInfoOwned, InputRecording, InputState, RecordBlock, SourceInfoOwned, SourceKind};
use ve_theme::icons::ph;
use ve_theme::props::Checkbox;
use ve_theme::{ActionButton, Tip, Tokens, Tone, UiExt as _};
use ww_si::exact_units::format::{Digits, Format};
use ww_si::exact_units::units::{Byte, Hertz};
use ww_si::exact_units::{Fraction, Rounding, Unit as _};
use ww_si::units::Sample;
use ww_si::{Count, Secs};

/// Why an input that another program did not give up does not record.
const HELD: &str = "Another program holds the input and does not share it: close the input there";
/// Why an input whose stream takes arguments does not record.
const ARGUMENTS: &str = "The stream opens only with arguments; open it from the device's API view instead";
/// Why an input of a device without a stable wire version does not record.
const WIRE_LINE: &str = "The device's API has no stable wire version, so its items could not be read back later: update its firmware";
/// Why an input that its device lists and does not have does not record.
const LACKING: &str = "This device does not have the input, though its firmware lists it; it is asked again once it is connected again";
/// Why an input does not record for a reason of a later version.
const NEWER: &str = "A newer Scopewright knows why this input cannot be recorded";

/// The digits of a size: three say enough, and the text keeps its width.
const SIZE_DIGITS: u8 = 3;
/// Bytes from which a size takes a prefix.
const KILO: Count<Byte, u64> = Count::new(1_000);
/// Millihertz in a hertz: a rate comes in millihertz.
// spirit-level: allow(exact-units-in-bodies) the denominator of a fraction of integers, which keeps every digit
const MILLIS_PER_UNIT: u128 = 1_000;
/// Nanoseconds times millihertz in one sample: a length comes in the one, a rate in the other.
const PER_SAMPLE: u128 = 1_000_000_000_000;
/// A minute, and below it an hour: the steps of the time that fits.
const MINUTE: Secs<u64> = Secs::new(60);
/// An hour.
const HOUR: Secs<u64> = Secs::new(3_600);
/// Between two facts of one line.
const BETWEEN: &str = " · ";

/// Where an input stands, as the row says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    Live,
    Recording,
    Quiet,
    /// Another program uses it: a recording takes it over.
    InUse,
    /// The program that uses it did not give it up.
    Held,
    Waiting,
    /// Its device is back, and its recording did not go on.
    Stuck,
    Absent,
    /// The device lists it and does not have it.
    Lacking,
}

impl Standing {
    /// Its glyph, its word, what the word means, and its tone.
    fn words(self) -> (&'static str, &'static str, &'static str, Tone) {
        match self {
            Self::Live => (ph::PULSE, "live", "The level is measured, nothing is saved.", Tone::Good),
            Self::Recording => (ph::RECORD, "recording", "Samples are being saved.", Tone::Crit),
            Self::Quiet => (ph::EAR_SLASH, "not listening", "The level is not measured here now.", Tone::Neutral),
            Self::InUse => (
                ph::EAR_SLASH,
                "not listening",
                "Another program uses the input. Recording takes it over.",
                Tone::Neutral,
            ),
            Self::Held => (ph::LOCK, "held", "Another program has the input.", Tone::Warn),
            Self::Waiting => (
                ph::HOURGLASS,
                "waiting for it",
                "It recorded as its device went, and goes on once the device is back.",
                Tone::Warn,
            ),
            Self::Stuck => (
                ph::WARNING,
                "stopped",
                "It recorded as its device went, and did not go on though the device is back.",
                Tone::Crit,
            ),
            Self::Absent => (ph::PLUGS, "not connected", "The computer does not see it.", Tone::Neutral),
            Self::Lacking => (
                ph::PROHIBIT,
                "not on this device",
                "The device lists the input and does not have it.",
                Tone::Neutral,
            ),
        }
    }

    /// Whether its level can be heard. The scale of one that cannot stays empty.
    fn has_level(self) -> bool {
        matches!(self, Self::Live | Self::Recording | Self::Quiet)
    }
}

/// Draws `source` with everything that belongs to it; what the person asked for.
pub(crate) fn row(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let key = Key::of(&source.source);
    let is_setting = !inputs::is_input(drawn.shown, source);
    let mut ask = first_line(ui, drawn, source);
    if inputs::is_camera(&source.source) {
        ask = ask.or(camera(ui, drawn, source));
        ui.add_space(Tokens::of_ui(ui).space.s);
        return ask;
    }
    if !is_setting {
        second_line(ui, drawn, source);
        ask = ask.or(meter::meter(ui, drawn, source, meter::Size::Row));
        let has_level = has_level(drawn, source);
        verdict::verdict(ui, drawn, source, has_level);
    }
    recorded(ui, drawn, source);
    ask = ask.or(trouble::trouble(ui, drawn, source));
    // the large view beside the list asks for the input that it shows
    if !wide::shows(drawn, source) {
        trouble::question(ui, drawn, source);
    }
    ask = ask.or(delay::delay(ui, drawn, source));
    if !is_setting && drawn.view.set_up.contains(&key) && !drawn.view.wide.beside() {
        lanes::lanes(ui, drawn, source);
        ask = ask.or(setup::set_up(ui, drawn, source));
    }
    ui.add_space(Tokens::of_ui(ui).space.s);
    ask
}

/// The row of the camera `source` under its first line: what its part draws, and Set up.
fn camera(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let is_beside = drawn.view.wide.beside();
    let place = if is_beside { PicturePlace::RowBeside } else { PicturePlace::Row };
    let ask = picture(ui, drawn, (source, place));
    if is_beside {
        return ask;
    }
    set_up_button(ui, drawn, source);
    let is_open = drawn.view.set_up.contains(&Key::of(&source.source));
    ask.or_else(|| if is_open { camera_set_up(ui, drawn, source) } else { None })
}

/// What the part of the camera `source` draws in `place`.
pub(crate) fn picture(ui: &mut Ui, drawn: &mut Drawn<'_>, (source, place): (&SourceInfoOwned, PicturePlace)) -> Option<Ask> {
    let input = Input {
        source,
        info: drawn.shown.input(&source.source),
        off: drawn.off(source),
    };
    drawn.parts.of(source)?.picture(ui, input, place)
}

/// Set up of the camera `source`: its part's rows alone, as it has no rate of samples, no tracks and no name of the hub.
pub(crate) fn camera_set_up(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let input = Input {
        source,
        info: drawn.shown.input(&source.source),
        off: drawn.off(source),
    };
    let part = drawn.parts.of(source)?;
    ui.push_id(("record.camera", source.source.role.0.as_str()), |ui| part.set_up(ui, input)).inner
}

/// Whether the level of `source` can be judged: a setting has none, nor has an input whose level cannot be heard now.
pub(crate) fn has_level(drawn: &Drawn<'_>, source: &SourceInfoOwned) -> bool {
    inputs::is_input(drawn.shown, source) && standing(drawn, source).has_level()
}

/// Whether the row of `source`, which stands as `stands`, has the state in a word: a setting is not measured, so it has
/// one only while it records or is away.
fn has_word(drawn: &Drawn<'_>, source: &SourceInfoOwned, stands: Standing) -> bool {
    if inputs::is_camera(&source.source) {
        // its part says it, in words of a camera
        return false;
    }
    inputs::is_input(drawn.shown, source) || matches!(stands, Standing::Recording | Standing::Absent | Standing::Lacking)
}

/// Draws what the row of `source` says of it without its name, its tick and its buttons: its state in a word, its
/// rate and bits, its tracks, and the length and size of its recording.
pub(crate) fn summary(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) {
    ui.horizontal_wrapped(|ui| {
        let stands = standing(drawn, source);
        if has_word(drawn, source, stands) {
            state(ui, stands);
        }
        format_facts(ui, drawn, source);
    });
    recorded(ui, drawn, source);
}

/// Why `source` cannot start to record now; `None` when it can, and while it records.
pub(crate) fn why_not(drawn: &Drawn<'_>, source: &SourceInfoOwned) -> Option<String> {
    if inputs::is_camera(&source.source) {
        return drawn.parts.why_not(source);
    }
    if let Some(block) = source.blocked {
        return Some(blocked(block).to_owned());
    }
    match standing(drawn, source) {
        Standing::Absent => Some(format!("{} is not connected: it records once it is back", device(drawn, source))),
        Standing::Waiting => Some(format!("{} is not connected: its recording goes on once it is back", device(drawn, source))),
        Standing::Stuck => Some(format!(
            "{} is back, but its recording did not go on: Record on tries it again",
            device(drawn, source)
        )),
        Standing::Held => Some(HELD.to_owned()),
        Standing::Lacking => Some(LACKING.to_owned()),
        Standing::InUse | Standing::Live | Standing::Recording | Standing::Quiet => None,
    }
}

/// Why an input with `block` never records.
const fn blocked(block: RecordBlock) -> &'static str {
    match block {
        RecordBlock::Arguments => ARGUMENTS,
        RecordBlock::WireLine => WIRE_LINE,
        RecordBlock::NotOnDevice => LACKING,
        RecordBlock::Unknown(_) => NEWER,
    }
}

/// `bytes` as a person reads a size: `999 B`, `134 MB`.
pub(crate) fn size(bytes: Count<Byte, u64>) -> String {
    if bytes < KILO {
        return format!("{} B", bytes.get());
    }
    Format::new().digits(Digits::significant(SIZE_DIGITS)).value(bytes.get(), &Byte::EXPR).to_string()
}

/// The name of the device of `source`: as the list calls it.
fn device<'a>(drawn: &Drawn<'a>, source: &'a SourceInfoOwned) -> &'a str {
    let role = source.source.role.0.as_str();
    drawn.shown.called(role)
}

/// Where `source` stands, as [state_now] tells and the session knows what it records.
fn standing(drawn: &Drawn<'_>, source: &SourceInfoOwned) -> Standing {
    let now = state_now(drawn, source);
    match now {
        Some(InputState::Waiting) => {
            let is_stuck = drawn.shown.input(&source.source).is_some_and(|info| info.stuck.is_some());
            return if is_stuck { Standing::Stuck } else { Standing::Waiting };
        }
        // a recording whose device went is not one that saves samples
        Some(InputState::Absent) => return Standing::Absent,
        _ if drawn.shown.records(&source.source) => return Standing::Recording,
        None if !source.live => return Standing::Absent,
        _ if source.blocked == Some(RecordBlock::NotOnDevice) => return Standing::Lacking,
        _ => {}
    }
    match now {
        // it stopped, and the next reading has not come
        Some(InputState::Listening | InputState::Recording) => Standing::Live,
        Some(InputState::Held) if is_refused(drawn, &Key::of(&source.source)) => Standing::Held,
        Some(InputState::Held) => Standing::InUse,
        _ => Standing::Quiet,
    }
}

/// Whether the input `key` was asked for, by Preview or a recording: one that is still held was not given up.
fn is_refused(drawn: &Drawn<'_>, key: &Key) -> bool {
    drawn.view.previews.contains(key) || drawn.view.refused.contains(key)
}

/// The state of `source` as its last reading says; a reading that says only that nothing is heard, as one does whose
/// stream ended, does not hide why the list says so.
fn state_now(drawn: &Drawn<'_>, source: &SourceInfoOwned) -> Option<InputState> {
    let info = drawn.listed(source);
    let heard = drawn.view.heard.get(&Key::of(&source.source)).and_then(verdict::Heard::last);
    match (heard.map(|heard| heard.state), info) {
        (None | Some(InputState::Closed), Some(away @ (InputState::Held | InputState::Waiting | InputState::Absent))) => Some(away),
        (heard, info) => heard.or(info),
    }
}

/// The tick and the name; at the right the state and the round button. A single input has neither tick nor button.
fn first_line(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let is_alone = inputs::only_input(drawn.shown).is_some_and(|only| only.source == source.source);
    let stands = standing(drawn, source);
    let has_word = has_word(drawn, source, stands);
    let why = why_not(drawn, source);
    let is_recorded = drawn.shown.records(&source.source);
    let (is_busy, is_stopping) = (drawn.busy, drawn.stopping);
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
                round_stop(ui, source, is_stopping)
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
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, is_enabled, on, source.name.as_str()));
    if response.changed() {
        if on {
            drawn.view.ticked.insert(key);
        } else {
            drawn.view.ticked.remove(&key);
        }
    }
}

/// The name, cut where the state begins; the tooltip has it whole, with its device and its kind.
fn name(ui: &mut Ui, drawn: &Drawn<'_>, source: &SourceInfoOwned) {
    let kind = match source.kind {
        SourceKind::Port => "A bus or port of the device",
        SourceKind::Meter => "A measurement of the device",
        SourceKind::Decoded => "The output of a decoder",
        SourceKind::Tape => "A track of a tape whose device is not connected",
        SourceKind::Property => "A property of the device: its value holds until the next",
        SourceKind::Unknown(_) => "A kind of source a newer Scopewright knows",
    };
    let label = ui.add(Label::new(inputs::short_name(drawn.shown, source)).truncate().show_tooltip_when_elided(false));
    // read aloud it stands alone, without the heading
    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, source.name.as_str()));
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
    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, word));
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
fn round_stop(ui: &mut Ui, source: &SourceInfoOwned, is_stopping: bool) -> Option<Ask> {
    let name = source.name.as_str();
    let tip = format!("Stops {name}. Others go on.");
    let button = ActionButton::icon(ph::STOP, format!("Stop {name}"), tip).disabled_because(is_stopping.then_some(STOPS));
    ui.add(button).clicked().then(|| Ask::Stop(Some(vec![source.source.clone()])))
}

/// The rate and bits, the tracks and the time that fits, then the button that opens Set up, and Preview.
fn second_line(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) {
    ui.horizontal_wrapped(|ui| {
        format_facts(ui, drawn, source);
        if !drawn.view.wide.beside() {
            set_up_button(ui, drawn, source);
        }
        if let Some(info) = drawn.shown.input(&source.source) {
            preview::preview(ui, drawn, (source, info));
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
pub(crate) fn format_text(format: &InputFormat) -> Option<String> {
    let rate = Fraction::checked_new(i128::from(format.rate.get()), MILLIS_PER_UNIT)?;
    let rate = Format::new().digits(Digits::All).value(rate, &Hertz::EXPR).to_string();
    Some(match format.bits {
        Some(bits) => format!("{rate}{BETWEEN}{}-bit", bits.get()),
        None => rate,
    })
}

/// How long the disk lasts for the input of `info` alone; `None` where its size or the space is not known.
fn fits(drawn: &Drawn<'_>, info: &InputInfoOwned) -> Option<String> {
    drawn.shown.disk_left?.get().checked_div(info.second?.get()).map(Secs::new).map(rough)
}

/// `time` as a person plans with it: "86 h", "12 min", "under 1 min".
fn rough(time: Secs<u64>) -> String {
    if time >= HOUR {
        format!("{} h", time.get() / HOUR.get())
    } else if time < MINUTE {
        "under 1 min".to_owned()
    } else {
        format!("{} min", time.get() / MINUTE.get())
    }
}

/// The length and size of the recording that runs, or of the last one; nothing before the first.
fn recorded(ui: &mut Ui, drawn: &Drawn<'_>, source: &SourceInfoOwned) {
    let heard = drawn.view.heard.get(&Key::of(&source.source)).and_then(verdict::Heard::last);
    let is_running = drawn.shown.records(&source.source);
    let info = drawn.shown.input(&source.source);
    // a reading or a list from before Record tells the last recording, not the one that runs
    let told = info.filter(|info| !is_running || is_of_running(info.state)).and_then(|info| info.recording);
    let heard = heard.filter(|heard| !is_running || is_of_running(heard.state));
    let Some(recording) = later(heard.and_then(|heard| heard.recording), told) else {
        return;
    };
    let samples = info.filter(|_| is_running).and_then(|info| samples(&recording, info.format.as_ref()?));
    ui.horizontal(|ui| {
        let number = recording.number.get();
        Tip::new(format!("Recording {number}"))
            .text("How long it is, in minutes and seconds.")
            .foot(samples.map(|samples| format!("About {} samples of each channel", samples.get())))
            .show(ui.monospace(length(recording.length)));
        // the first blocks wait in memory: 0 B would read as nothing recorded
        if recording.stored.get() > 0 {
            Tip::new("Size")
                .text("What the recording takes in the project.")
                .show(ui.monospace(size(recording.stored)));
        }
        if !is_running {
            Tip::new("Saved").text("The recording is in the project.").show(ui.muted_label("saved"));
        }
    });
}

/// Whether the recording an input in `state` tells is the one that runs: it was read after the start.
fn is_of_running(state: InputState) -> bool {
    matches!(state, InputState::Recording | InputState::Waiting | InputState::Absent)
}

/// The samples of each channel that `recording`, which runs at `format`, has; `None` past what can be counted.
fn samples(recording: &InputRecording, format: &InputFormat) -> Option<Count<Sample, u64>> {
    let length = u128::try_from(recording.length.get()).ok()?;
    u64::try_from(length.checked_mul(u128::from(format.rate.get()))? / PER_SAMPLE).ok().map(Count::new)
}

/// The further one of what a reading and the list tell of the same input: the higher number, then the longer.
fn later(heard: Option<InputRecording>, told: Option<InputRecording>) -> Option<InputRecording> {
    let place = |recording: &InputRecording| (recording.number.get(), recording.length.get());
    heard.into_iter().chain(told).max_by_key(place)
}

/// `length` as minutes and seconds: "1:15".
pub(crate) fn length(length: SessionSpan) -> String {
    let whole: Secs<i64> = length.to_saturating(Rounding::Floor);
    ve_basics::countdown(0, whole.get().max(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::SessionTime;
    use sw_api::sw_session_api::{InputBlock, InputRate};
    use ww_si::Nanos;

    #[test]
    fn a_recording_tells_its_samples_from_its_length_and_rate() {
        let recording = InputRecording {
            number: Count::new(1),
            since: SessionTime::new(Nanos::new(0)),
            length: Nanos::new(2_500_000_000),
            stored: Count::new(0),
            gaps: Count::new(0),
            lost: Nanos::new(0),
            last_gap: None,
            is_split: false,
        };
        let format = InputFormat {
            rate: InputRate::new(48_000_000),
            bits: Some(Count::new(24)),
            block: InputBlock::Default,
        };
        assert_eq!(samples(&recording, &format), Some(Count::new(120_000)), "2.5 s at 48 kHz");
    }

    #[test]
    fn a_nearly_full_disk_never_reads_zero_minutes() {
        assert_eq!(rough(Secs::new(59)), "under 1 min");
        assert_eq!(rough(Secs::new(60)), "1 min");
        assert_eq!(rough(Secs::new(7_199)), "1 h");
    }

    #[test]
    fn what_was_read_before_the_start_is_not_the_recording_that_runs() {
        assert!(!is_of_running(InputState::Listening), "read before Record");
        assert!(is_of_running(InputState::Recording), "read while it runs");
        assert!(is_of_running(InputState::Waiting), "it runs on once the device is back");
    }
}
