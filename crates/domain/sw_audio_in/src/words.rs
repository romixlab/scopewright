//! Values in the panel's words: rates and counts with their digits grouped, gains and drifts with a true minus, a
//! take's length, a USB identity cut to its tail, and what the card's output says of each rate it took.

use crate::read::Card;
use eventfull_audio_in::{Format, Gain, Rate, SampleKind, SessionState};

/// The minus sign the panel writes: U+2212, as wide as the plus, not the hyphen.
pub const MINUS: char = '\u{2212}';

/// What stands for the part of a USB location path cut away.
pub const CUT: char = '…';

/// `n` with its digits in groups of three: `28 800 000`.
pub fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(digit);
    }
    out
}

/// A rate as the probe table writes it: `96 000 Hz`.
pub fn rate(rate: Rate) -> String {
    format!("{} Hz", grouped(u64::from(rate.get())))
}

/// A format without its rate: `2 ch int 24/32 0x3`.
pub fn shape(format: &Format) -> String {
    let kind = match format.kind {
        SampleKind::Int => "int",
        SampleKind::Float => "float",
        SampleKind::Unknown(_) => "unknown kind",
    };
    let (channels, valid, container) = (format.channels.get(), format.valid.get(), format.container.get());
    format!("{channels} ch {kind} {valid}/{container} {:#x}", format.mask.bits)
}

/// A format as the format list writes it: `96000 Hz 2 ch int 24/32 0x3`.
pub fn format(format: &Format) -> String {
    format!("{} Hz {}", format.rate.get(), shape(format))
}

/// `value` with `decimals` decimals, its sign a true minus: `−12.5`.
pub fn signed(value: f64, decimals: usize) -> String {
    let text = format!("{value:.decimals$}");
    match text.strip_prefix('-') {
        Some(magnitude) if magnitude.chars().any(|c| c.is_ascii_digit() && c != '0') => format!("{MINUS}{magnitude}"),
        Some(magnitude) => magnitude.to_owned(),
        None => text,
    }
}

/// A gain in whole decibels where it is one: `−12 dB`, `0 dB`, `−3.5 dB`.
pub fn gain(gain: Gain) -> String {
    let db = f64::from(gain.get());
    let decimals = if (db - db.round()).abs() < 0.05 { 0 } else { 1 };
    format!("{} dB", signed(db, decimals))
}

/// How long `frames` at `rate` last, as the panel writes a take's length: `5:00.04`, `63:07.52`.
pub fn length(frames: u64, rate: Rate) -> String {
    let rate = u64::from(rate.get()).max(1);
    let hundredths = frames.saturating_mul(100) / rate;
    let (minutes, rest) = (hundredths / 6_000, hundredths % 6_000);
    format!("{minutes}:{:02}.{:02}", rest / 100, rest % 100)
}

/// A USB identity cut to the tail of its location path: `usb:1397:0507@…USBROOT(0)-7`; as it is with no path, or one
/// of a single part.
pub fn usb_tail(identity: &str) -> String {
    let Some((head, path)) = identity.split_once('@') else {
        return identity.to_owned();
    };
    match path.rsplit_once('#') {
        Some((_, tail)) => format!("{head}@{CUT}{tail}"),
        None => identity.to_owned(),
    }
}

/// What the card's other endpoints say of a rate it took.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateNote {
    /// Another endpoint of the device runs at this rate: the device keeps it.
    OutputsRate,
    /// Another endpoint of the device runs at another rate: the device may refuse this one while it does.
    MayBeRefused,
}

impl RateNote {
    /// Its words in the probe table.
    pub fn word(self) -> &'static str {
        match self {
            Self::OutputsRate => "output's rate",
            Self::MayBeRefused => "may be refused",
        }
    }
}

/// What the card's other endpoints, as its state reads them now, say of `rate`: `None` while none of them plays.
pub fn rate_note(card: &Card, rate: Rate) -> Option<RateNote> {
    let playing =
        card.state.same_device.iter().filter(|other| {
            other.sessions.iter().any(|session| matches!(session.state, SessionState::Active)) && other.shared_rate.is_some()
        });
    let rates: Vec<Rate> = playing.filter_map(|other| other.shared_rate).collect();
    if rates.is_empty() {
        None
    } else if rates.contains(&rate) {
        Some(RateNote::OutputsRate)
    } else {
        Some(RateNote::MayBeRefused)
    }
}
