//! Set up of an input: its name, its tracks, its rate and bits, then what its kind adds, and Technical details.

use crate::drawn::Drawn;
use crate::model::{Ask, Key, Shown};
use crate::parts::Input;
use crate::{missed, mode, tracks};
use egui::{CollapsingHeader, Ui};
use sw_api::sw_devices_api::LABEL_MAX;
use sw_api::sw_session_api::{
    InputBlock, InputChoiceOwned, InputFormat, InputInfoOwned, InputMode, InputRate, InputScaleOwned, InputState, SourceInfoOwned,
    SourceKind,
};
use ve_theme::props::{Facts, PropertyRow, Segmented, TextField};
use ve_theme::{Tip, UiExt as _};
use ww_si::units::{Bit, Byte};
use ww_si::{Count, Secs};

/// The row of the person's name of a device.
const NAME: &str = "Name";
/// The heading over the rate and the bits.
const QUALITY: &str = "Quality";
/// The row of the rates.
const RATE: &str = "Rate, kHz";
/// The row of the bits.
const BITS: &str = "Bits";
/// The fold of what an engineer asks.
const TECHNICAL: &str = "Technical details";
/// The name of the row of the role.
const KNOWN_AS: &str = "Known as";

/// Why a track of a tape and a device that is away take no name.
const AWAY: &str = "The device is not connected: name it once it is back";
/// Why the output of a decoder takes no name.
const DECODED: &str = "A decoder gives this input: there is no device to name";

/// Why the bits wait for a rate.
const NO_RATE: &str = "Choose a rate first";
/// Why bits another rate has are off.
const NOT_AT_RATE: &str = "The input does not offer these bits at the chosen rate";

/// From here on a length is told in hours, and from [DAYS_FROM] on in days: below two of a unit the smaller one says
/// more.
const HOURS_FROM: Secs<u64> = Secs::new(2 * 3_600);
/// From here on a length is told in days.
const DAYS_FROM: Secs<u64> = Secs::new(2 * 86_400);
/// The units a length is told in.
const MINUTE: Secs<u64> = Secs::new(60);
const HOUR: Secs<u64> = Secs::new(3_600);
const DAY: Secs<u64> = Secs::new(86_400);

/// Draws the set-up of `source`; what the person asked for. A name goes to [View::renamed][crate::drawn::View::renamed].
pub(crate) fn set_up(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let shown = drawn.shown;
    let input = Input {
        source,
        info: shown.input(&source.source),
        off: drawn.off(source),
    };
    // two inputs can have their set-up open at once
    let salt = ("record.set-up", source.source.role.0.as_str(), source.source.path.as_str());
    ui.push_id(salt, |ui| {
        // a click elsewhere sets the typed name and asks for its own in one frame: both count
        if let Some(renamed) = name(ui, shown, input) {
            drawn.view.renamed = Some(renamed);
        }
        let mut ask = tracks::tracks(ui, input);
        ask = ask.or(mode::mode(ui, input));
        ask = ask.or(quality(ui, shown, input));
        ask = ask.or(mode::ask_rates(ui, input));
        if let Some(part) = drawn.parts.of(source) {
            ask = ask.or(part.set_up(ui, input));
        }
        technical(ui, drawn, input);
        ask
    })
    .inner
}

/// The person's name of the device of `input`. It can change while the input records.
fn name(ui: &mut Ui, shown: &Shown, input: Input<'_>) -> Option<Ask> {
    let role = input.source.source.role.0.as_str();
    let off = unnamed(input.source.kind, input.info.map(|info| info.state));
    let field = PropertyRow::new(NAME).tooltip("Your name for this device").inline().show(ui, |ui| {
        TextField::new(shown.label(role).unwrap_or_default())
            .label(format!("Name of {}", shown.unnamed(role)))
            .hint(shown.unnamed(role))
            .tooltip("Your name for this device and its inputs. The Devices page shows it too. Empty removes it")
            .id_salt("name")
            .char_limit(LABEL_MAX)
            .trim()
            .disabled_because(off)
            .show(ui)
    });
    let field = field.inner;
    let typed = field.committed.clone()?;
    if typed.len() > LABEL_MAX {
        // the command refuses it and says why; the text stays in the field to be shortened
        field.refuse(ui.ctx());
    }
    let name = (!typed.is_empty()).then_some(typed);
    Some(Ask::Name { role: role.to_owned(), name })
}

/// Why the device of an input of `kind` in `state` takes no name now; `None` when it does. The hub names only a device it
/// finds.
fn unnamed(kind: SourceKind, state: Option<InputState>) -> Option<&'static str> {
    match (kind, state) {
        (SourceKind::Decoded, _) => Some(DECODED),
        (SourceKind::Tape, _) | (_, Some(InputState::Absent | InputState::Waiting)) => Some(AWAY),
        _ => None,
    }
}

/// The rate and the bits of the next recording and what they take on the disk; the format a click asks for. Nothing for
/// an input without a rate, such as a bus.
fn quality(ui: &mut Ui, shown: &Shown, input: Input<'_>) -> Option<Ask> {
    let info = input.info?;
    if info.format.is_none() && info.choices.is_empty() {
        return None;
    }
    Tip::new(QUALITY).text("What the next recording of this input is made at").show(ui.strong(QUALITY));
    let picked = if info.choices.is_empty() || info.mode == InputMode::Shared {
        fixed(ui, info);
        None
    } else {
        let picked = rate(ui, info, input.off);
        picked.or(bits(ui, info, input.off))
    };
    let kept = missed::choice(ui, input);
    if let Some(second) = info.second {
        room(ui, shown, second);
    }
    picked.map(|format| Ask::SetFormat(input.source.source.clone(), format)).or(kept)
}

/// The rate and bits of an input that tells no other.
fn fixed(ui: &mut Ui, info: &InputInfoOwned) {
    let Some(format) = info.format else {
        return;
    };
    let only = no_choice(info);
    PropertyRow::new(RATE).tooltip("How often the input measures").inline().show(ui, |ui| {
        let text = kilohertz(format.rate);
        Tip::new(text.as_str()).text(only).show(ui.label(text.as_str()));
    });
    if let Some(bits) = format.bits {
        PropertyRow::new(BITS).tooltip("How finely each sample is measured").inline().show(ui, |ui| {
            let text = bits.get().to_string();
            Tip::new(text.as_str()).text(only).show(ui.label(text.as_str()));
        });
    }
}

/// Why the input of `info` tells no other rate and bits. One that is held or away cannot be asked for them.
fn no_choice(info: &InputInfoOwned) -> &'static str {
    if info.mode == InputMode::Shared {
        return "The system sets the rate and bits of a card it shares";
    }
    match info.state {
        InputState::Held => "Another program has the input: it tells its other rates and bits once that program lets go",
        InputState::Absent | InputState::Waiting => "The input is not connected: it tells its other rates and bits once it is back",
        _ if info.asks_rates => "The card tells its other rates and bits once it is asked",
        _ => "The input offers no other",
    }
}

/// The rates `info` offers; the format a click asks for. With `off` none is on.
fn rate(ui: &mut Ui, info: &InputInfoOwned, off: Option<&str>) -> Option<InputFormat> {
    let now = info.format.map(|format| format.rate);
    let mut picked = now;
    PropertyRow::new(RATE)
        .tooltip("How often the input measures: a higher rate keeps faster changes")
        .inline()
        .show(ui, |ui| {
            let mut control = Segmented::new(&mut picked).digits();
            for rate in rates(&info.choices) {
                let why = off.or(rate_refused(&info.choices, rate));
                control = control.item_if(Some(rate), kilohertz(rate), rate_tip(rate, &info.scale), why);
            }
            control.show(ui)
        });
    let rate = picked.filter(|_| picked != now)?;
    Some(at_rate(info, rate))
}

/// The bits `info` offers; the format a click asks for. Nothing for an input without a choice of them.
fn bits(ui: &mut Ui, info: &InputInfoOwned, off: Option<&str>) -> Option<InputFormat> {
    let offered = depths(&info.choices);
    if offered.is_empty() {
        return None;
    }
    let now = info.format.and_then(|format| format.bits);
    let mut picked = now;
    PropertyRow::new(BITS).tooltip("How finely each sample is measured").inline().show(ui, |ui| {
        let mut control = Segmented::new(&mut picked).digits();
        for depth in offered {
            let why = off.or(match info.format {
                Some(format) => bits_refused(&info.choices, format.rate, depth),
                None => Some(NO_RATE),
            });
            let text = depth.get().to_string();
            control = control.item_if(Some(depth), text.as_str(), format!("{text} bits a sample"), why);
        }
        control.show(ui)
    });
    let bits = picked.filter(|_| picked != now)?;
    info.format.map(|format| InputFormat { bits: Some(bits), ..format })
}

/// What a recording at `second` bytes a second takes, and the time that fits on the disk once its space is known.
fn room(ui: &mut Ui, shown: &Shown, second: Count<Byte, u64>) {
    let takes = format!("{} a minute.", size(Count::new(second.get().saturating_mul(60))));
    let fits = shown.disk_left.and_then(|left| left.get().checked_div(second.get())).map(Secs::new);
    let (text, about) = match (fits, &shown.disk_unread) {
        (Some(fits), _) => (
            format!("{takes} Room for {}.", length(fits)),
            "What this input takes on the disk, and how long it can record alone until the disk is full".to_owned(),
        ),
        (None, Some(why)) => (takes, format!("What this input takes on the disk. The space left did not read: {why}")),
        (None, None) => (takes, "What this input takes on the disk".to_owned()),
    };
    Tip::new("Size").text(about).show(ui.muted_label(text));
}

/// The fold of Technical details: the role, then what the kind of input adds. The view keeps whether it is open.
fn technical(ui: &mut Ui, drawn: &mut Drawn<'_>, input: Input<'_>) {
    let key = Key::of(&input.source.source);
    let open = drawn.view.details.contains(&key);
    let fold = CollapsingHeader::new(TECHNICAL).id_salt("technical").open(Some(open)).show(ui, |ui| {
        let role = input.source.source.role.0.as_str();
        Facts::new("known-as").show(ui, |facts| {
            facts.fact_mono(KNOWN_AS, role, "The role of the device: scripts, commands and agents name it by this");
        });
        if let Some(part) = drawn.parts.of(input.source) {
            part.details(ui, input);
        }
    });
    let about = "Clock, buffer, driver, port and everything the device was asked";
    let header = Tip::new(TECHNICAL).text(about).show(fold.header_response);
    if header.clicked() {
        if open {
            drawn.view.details.remove(&key);
        } else {
            drawn.view.details.insert(key);
        }
    }
}

/// The rates of `choices`, each once, the lowest first; as few as the choices, which the contract bounds.
fn rates(choices: &[InputChoiceOwned]) -> Vec<InputRate> {
    let mut rates: Vec<InputRate> = choices.iter().map(|choice| choice.rate).collect();
    rates.sort_by_key(|rate| rate.get());
    rates.dedup();
    rates
}

/// The bits of `choices`, each once, the fewest first.
fn depths(choices: &[InputChoiceOwned]) -> Vec<Count<Bit, u8>> {
    let mut depths: Vec<Count<Bit, u8>> = choices.iter().filter_map(|choice| choice.bits).collect();
    depths.sort_by_key(|depth| depth.get());
    depths.dedup();
    depths
}

/// Why no choice at `rate` can be taken; `None` while one can.
fn rate_refused(choices: &[InputChoiceOwned], rate: InputRate) -> Option<&str> {
    let mut at_rate = choices.iter().filter(|choice| choice.rate == rate);
    let first = at_rate.next()?.refused.as_ref()?;
    at_rate.all(|choice| choice.refused.is_some()).then_some(first.as_str())
}

/// Why `bits` cannot be taken at `rate`; `None` when they can.
fn bits_refused(choices: &[InputChoiceOwned], rate: InputRate, bits: Count<Bit, u8>) -> Option<&str> {
    let choice = choices.iter().find(|choice| choice.rate == rate && choice.bits == Some(bits));
    match choice {
        Some(choice) => choice.refused.as_ref().map(|why| why.as_str()),
        None => Some(NOT_AT_RATE),
    }
}

/// The format of `info` moved to `rate`: with the bits it has, else with the most the rate takes.
fn at_rate(info: &InputInfoOwned, rate: InputRate) -> InputFormat {
    let now = info.format.and_then(|format| format.bits);
    let taken = info.choices.iter().filter(|choice| choice.rate == rate && choice.refused.is_none());
    let offered: Vec<Count<Bit, u8>> = taken.filter_map(|choice| choice.bits).collect();
    let kept = now.filter(|bits| offered.contains(bits));
    let bits = kept.or(offered.into_iter().max_by_key(|bits| bits.get()));
    let block = info.format.map_or(InputBlock::Default, |format| format.block);
    InputFormat { rate, bits, block }
}

/// `rate` in kilohertz, without the unit: `44.1`.
fn kilohertz(rate: InputRate) -> String {
    (rate.get() as f64 / 1e6).to_string()
}

/// What recording at `rate` keeps: half of it, the highest frequency it can hold.
fn rate_tip(rate: InputRate, scale: &InputScaleOwned) -> String {
    let highest = kilohertz(InputRate::new(rate.get() / 2));
    let what = match scale {
        InputScaleOwned::FullScale => "sounds",
        _ => "changes",
    };
    format!("{} kHz: {what} up to {highest} kHz", kilohertz(rate))
}

/// `bytes` for people, in decimal units as disks are sold: `17 MB`, `1.4 GB`.
fn size(bytes: Count<Byte, u64>) -> String {
    let mut left = bytes.get() as f64;
    if left < 1e3 {
        return format!("{left} B");
    }
    for unit in ["kB", "MB", "GB"] {
        left /= 1e3;
        if left < 9.95 {
            return format!("{left:.1} {unit}");
        }
        if left < 999.5 {
            return format!("{left:.0} {unit}");
        }
    }
    format!("{:.1} TB", left / 1e3)
}

/// `time` for people, whole and never more than there is: `45 minutes`, `12 hours`, `3 days`.
fn length(time: Secs<u64>) -> String {
    let whole = |unit: Secs<u64>| time.get() / unit.get();
    if time >= DAYS_FROM {
        format!("{} days", whole(DAY))
    } else if time >= HOURS_FROM {
        format!("{} hours", whole(HOUR))
    } else {
        match whole(MINUTE) {
            0 => "less than a minute".to_owned(),
            1 => "1 minute".to_owned(),
            minutes => format!("{minutes} minutes"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
    use sw_api::sw_session_api::WhenBack;
    use ww_api::prelude::MaxLen;

    /// The rate of `hertz`.
    fn at(hertz: u64) -> InputRate {
        InputRate::new(hertz * 1_000)
    }

    fn choice(hertz: u64, bits: u8, refused: Option<&str>) -> InputChoiceOwned {
        let refused = refused.map(|why| MaxLen::new(why.to_owned()).expect("a short reason"));
        InputChoiceOwned { rate: at(hertz), bits: Some(Count::new(bits)), refused }
    }

    /// A card at 48 kHz and 24 bits that takes 96 kHz at 16 bits alone, and no 192 kHz.
    fn card() -> InputInfoOwned {
        let choices = vec![
            choice(192_000, 24, Some("the device refused it")),
            choice(48_000, 16, None),
            choice(48_000, 24, None),
            choice(96_000, 16, None),
            choice(96_000, 24, Some("the bus is too slow")),
        ];
        InputInfoOwned {
            source: SourceRefOwned {
                role: RoleOwned(MaxLen::new("audio0".to_owned()).expect("short")),
                path: MaxLen::new("samples".to_owned()).expect("short"),
            },
            state: InputState::Closed,
            users: MaxLen::new(Vec::new()).expect("empty"),
            scale: InputScaleOwned::FullScale,
            format: Some(InputFormat {
                rate: at(48_000),
                bits: Some(Count::new(24)),
                block: InputBlock::Shortest,
            }),
            choices: MaxLen::new(choices).expect("few"),
            second: None,
            when_back: WhenBack::Resume,
            recording: None,
            listens_when_asked: true,
            mode: InputMode::Exclusive,
            sharing: None,
            asks_rates: false,
            missed: None,
            stuck: None,
        }
    }

    #[test]
    fn each_rate_and_each_depth_is_offered_once_in_order() {
        let card = card();
        assert_eq!(rates(&card.choices), [at(48_000), at(96_000), at(192_000)], "three rates");
        assert_eq!(depths(&card.choices), [Count::new(16), Count::new(24)], "two depths");
    }

    #[test]
    fn a_rate_is_off_only_when_none_of_its_bits_are_taken() {
        let card = card();
        assert_eq!(rate_refused(&card.choices, at(192_000)), Some("the device refused it"), "nothing at 192 kHz");
        assert_eq!(rate_refused(&card.choices, at(96_000)), None, "16 bits are taken at 96 kHz");
    }

    #[test]
    fn bits_are_off_with_the_reason_at_the_chosen_rate() {
        let card = card();
        let why = |hertz, bits| bits_refused(&card.choices, at(hertz), Count::new(bits));
        assert_eq!(why(48_000, 24), None, "taken");
        assert_eq!(why(96_000, 24), Some("the bus is too slow"), "the card's own reason");
        assert_eq!(why(192_000, 16), Some(NOT_AT_RATE), "not listed at this rate");
    }

    #[test]
    fn only_a_device_that_is_there_takes_a_name() {
        assert_eq!(unnamed(SourceKind::Port, Some(InputState::Recording)), None, "a name is no part of the recording");
        assert_eq!(unnamed(SourceKind::Port, Some(InputState::Closed)), None, "a card that is found and not open");
        assert_eq!(unnamed(SourceKind::Property, None), None, "a setting of a device");
        assert_eq!(unnamed(SourceKind::Port, Some(InputState::Absent)), Some(AWAY));
        assert_eq!(unnamed(SourceKind::Port, Some(InputState::Waiting)), Some(AWAY));
        assert_eq!(unnamed(SourceKind::Tape, None), Some(AWAY));
        assert_eq!(unnamed(SourceKind::Decoded, None), Some(DECODED));
    }

    #[test]
    fn a_held_input_does_not_claim_to_offer_one_rate() {
        let said = |state| no_choice(&InputInfoOwned { state, ..card() });
        assert!(said(InputState::Held).starts_with("Another program"), "it was not asked");
        assert!(said(InputState::Absent).starts_with("The input is not connected"), "it was not asked");
        assert_eq!(said(InputState::Closed), "The input offers no other");
        let unasked = InputInfoOwned { asks_rates: true, ..card() };
        assert!(no_choice(&unasked).contains("once it is asked"), "nobody asked it yet");
        let shared = InputInfoOwned { mode: InputMode::Shared, ..card() };
        assert!(no_choice(&shared).starts_with("The system sets"), "it is not the card's to choose");
    }

    #[test]
    fn a_new_rate_keeps_the_block_and_takes_the_bits_it_can() {
        let mut card = card();
        let moved = at_rate(&card, at(96_000));
        let expected = InputFormat {
            rate: at(96_000),
            bits: Some(Count::new(16)),
            block: InputBlock::Shortest,
        };
        assert_eq!(moved, expected, "24 bits are refused at 96 kHz");

        card.format = Some(InputFormat {
            rate: at(96_000),
            bits: Some(Count::new(16)),
            block: InputBlock::Default,
        });
        assert_eq!(at_rate(&card, at(48_000)).bits, Some(Count::new(16)), "the bits stay where the rate takes them");
        card.format = None;
        assert_eq!(at_rate(&card, at(48_000)).bits, Some(Count::new(24)), "the most bits without a format");
    }

    #[test]
    fn a_rate_tells_the_highest_sound_it_keeps() {
        assert_eq!(kilohertz(at(44_100)), "44.1", "no zeros at the end");
        let tip = rate_tip(at(48_000), &InputScaleOwned::FullScale);
        assert_eq!(tip, "48 kHz: sounds up to 24 kHz", "a sound card");
        let tip = rate_tip(at(1_000), &InputScaleOwned::Open);
        assert_eq!(tip, "1 kHz: changes up to 0.5 kHz", "an ADC");
    }

    #[test]
    fn a_size_is_short_and_decimal() {
        let said = |bytes: u64| size(Count::new(bytes));
        assert_eq!(said(999), "999 B", "bytes are whole");
        assert_eq!(said(17_280_000), "17 MB", "a minute of stereo at 48 kHz and 24 bits");
        assert_eq!(said(1_440_000_000), "1.4 GB", "one decimal below ten");
        assert_eq!(said(2_500_000_000_000), "2.5 TB", "the largest unit");
    }

    #[test]
    fn a_length_is_told_in_the_largest_unit_it_has_two_of() {
        let said = |seconds| length(Secs::new(seconds));
        assert_eq!(said(59), "less than a minute", "nearly full");
        assert_eq!(said(7_199), "119 minutes", "below two hours");
        assert_eq!(said(7_200), "2 hours", "two hours");
        assert_eq!(said(172_799), "47 hours", "below two days");
        assert_eq!(said(259_200), "3 days", "days");
    }
}
