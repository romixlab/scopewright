//! The signals that a file defines: those that are taken in, and what is said of the others.

use super::scopes::Scopes;
use std::collections::{BTreeMap, BTreeSet};
use sw_items::wave::{WAVE_PLANE_MAX, WaveWidth};
use ww_si::Count;
use ww_si::units::Item;

/// Most signals that are taken in at once, each as a track.
pub const SIGNALS_MAX: usize = 1_000;
/// Most bits of a signal.
const WIDTH_MAX: WaveWidth = WaveWidth::new(WAVE_PLANE_MAX as u32 * 8);
/// Most signals left out, and most second names, that are told one by one.
const TOLD_MAX: usize = 200;
/// Longest name of a track before the number that tells it from an equal one, in bytes.
const LABEL_MAX: usize = 240;
/// Longest code of a signal, in bytes. A longer one names no signal.
const CODE_MAX: usize = 32;

/// What a signal has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// So many bits, each with a level.
    Levels(WaveWidth),
    /// A real number.
    Number,
    /// A text.
    Text,
    /// Nothing but the times at which it happened.
    Event,
}

/// A signal that is taken in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    /// Its name with the scopes around it, `top.cpu.pc[7:0]`, which no other has.
    pub label: String,
    /// What it has.
    pub kind: Kind,
}

/// A definition as the file has it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Defined<'d> {
    pub(super) kind: &'d str,
    pub(super) width: &'d str,
    pub(super) code: &'d [u8],
    pub(super) name: &'d str,
}

/// Sentences on things of one kind, the first of them alone, and how many there are.
#[derive(Debug, Clone, Default)]
pub struct Told {
    texts: Vec<String>,
    count: Count<Item, u64>,
}

impl Told {
    fn add(&mut self, text: impl FnOnce() -> String) {
        self.count = Count::new(self.count.get().saturating_add(1));
        if self.texts.len() < TOLD_MAX {
            self.texts.push(text());
        }
    }

    /// The sentences of the first of them.
    pub fn texts(&self) -> &[String] {
        &self.texts
    }

    /// How many more there are.
    pub fn more(&self) -> Count<Item, u64> {
        Count::new(self.count.get().saturating_sub(self.texts.len() as u64))
    }
}

/// The signals of a file.
#[derive(Debug, Default)]
pub struct Signals {
    /// Its scopes.
    pub scopes: Scopes,
    taken: Vec<Signal>,
    /// The place of each signal taken in, by its code.
    codes: BTreeMap<Vec<u8>, usize>,
    labels: BTreeSet<String>,
    defined: Count<Item, u64>,
    unpicked: Count<Item, u64>,
    over: Count<Item, u64>,
    unfit: Told,
    twins: Told,
}

/// Counts one more.
pub(super) fn count(items: &mut Count<Item, u64>) {
    *items = Count::new(items.get().saturating_add(1));
}

impl Signals {
    /// None yet, of a file whose scopes are `scopes`.
    pub(super) fn new(scopes: Scopes) -> Self {
        Self { scopes, ..Self::default() }
    }

    /// Takes a definition in the scope that the definitions are in.
    pub(super) fn define(&mut self, defined: Defined<'_>) {
        count(&mut self.defined);
        if !self.scopes.count() {
            return count(&mut self.unpicked);
        }
        let label = label(&self.scopes.here(), defined.name);
        let kind = match kind(&defined) {
            Ok(kind) => kind,
            Err(why) => return self.unfit.add(|| format!("{label}: {why}.")),
        };
        if let Some(signal) = self.codes.get(defined.code).and_then(|place| self.taken.get(*place)) {
            return self.twins.add(|| format!("{label} is the same signal as {}.", signal.label));
        }
        if self.taken.len() >= SIGNALS_MAX {
            return count(&mut self.over);
        }
        let label = unique(&label, &mut self.labels);
        self.codes.insert(defined.code.to_vec(), self.taken.len());
        self.taken.push(Signal { label, kind });
    }

    /// Those that are taken in, at most [SIGNALS_MAX].
    pub fn taken(&self) -> &[Signal] {
        &self.taken
    }

    /// The place of the signal with `code` among those taken in, and what it has.
    pub(super) fn find(&self, code: &[u8]) -> Option<(usize, Kind)> {
        let place = *self.codes.get(code)?;
        Some((place, self.taken.get(place)?.kind))
    }

    /// The codes of those taken in, each with the place of its signal among them, in the order of the codes.
    pub(crate) fn codes(&self) -> impl Iterator<Item = (&[u8], usize)> {
        self.codes.iter().map(|(code, place)| (code.as_slice(), *place))
    }

    /// How many the file defines, a signal with two names twice.
    pub fn defined(&self) -> Count<Item, u64> {
        self.defined
    }

    /// How many are left out as there is no room for more.
    pub fn over(&self) -> Count<Item, u64> {
        self.over
    }

    /// Those that can't be shown, each with the reason.
    pub fn unfit(&self) -> &Told {
        &self.unfit
    }

    /// The further names of signals that have a track by another one.
    pub fn twins(&self) -> &Told {
        &self.twins
    }

    /// Whether every signal of the file has a track, so that a change of no signal is a fault of the file.
    pub(super) fn is_whole(&self) -> bool {
        let is_none = |told: &Told| told.count.get() == 0;
        self.over.get() == 0 && self.unpicked.get() == 0 && is_none(&self.unfit)
    }
}

/// What a signal has that is `defined` so; the error is a reason without its full stop.
fn kind(defined: &Defined<'_>) -> Result<Kind, String> {
    if defined.code.is_empty() || defined.code.len() > CODE_MAX {
        return Err("its definition is damaged".to_owned());
    }
    match defined.kind.to_ascii_lowercase().as_str() {
        "real" | "realtime" | "real_parameter" | "shortreal" => Ok(Kind::Number),
        "string" => Ok(Kind::Text),
        "event" => Ok(Kind::Event),
        "port" => Err("a port of an extended VCD file, which has strengths and is not read".to_owned()),
        _ => match defined.width.parse::<u32>() {
            Ok(0) => Err("it has no bits".to_owned()),
            Ok(width) if width > WIDTH_MAX.get() => Err(format!("it has {width} bits, and at most {} are read", WIDTH_MAX.get())),
            Ok(width) => Ok(Kind::Levels(WaveWidth::new(width))),
            Err(_) => Err("its definition does not say how many bits it has".to_owned()),
        },
    }
}

/// The name of a signal called `name` in the scope at `path`. Of a long one the middle is left out, so that its first scopes
/// and its own name stay.
fn label(path: &str, name: &str) -> String {
    let whole = if path.is_empty() {
        name.to_owned()
    } else {
        format!("{path}.{name}")
    };
    if whole.len() <= LABEL_MAX {
        return whole;
    }
    let head = whole.floor_char_boundary(LABEL_MAX / 2 - '…'.len_utf8());
    let tail = whole.ceil_char_boundary(whole.len() - LABEL_MAX / 2);
    format!("{}…{}", whole.get(..head).unwrap_or_default(), whole.get(tail..).unwrap_or_default())
}

/// `said`, with a number behind it where one of `taken` is the same.
fn unique(said: &str, taken: &mut BTreeSet<String>) -> String {
    let mut made = said.to_owned();
    let mut number = 2_u32;
    while !taken.insert(made.clone()) {
        made = format!("{said}~{number}");
        number += 1;
    }
    made
}

#[cfg(test)]
mod tests {
    use super::{Defined, Kind, LABEL_MAX, SIGNALS_MAX, Scopes, Signals, WaveWidth, label};
    use std::collections::BTreeSet;

    fn wire<'d>(code: &'d str, name: &'d str) -> Defined<'d> {
        Defined { kind: "wire", width: "1", code: code.as_bytes(), name }
    }

    #[test]
    fn a_signal_has_the_name_of_its_scopes_and_no_two_have_one() {
        let mut signals = Signals::default();
        signals.define(wire("!", "clk"));
        signals.scopes.enter("top");
        signals.define(wire("\"", "clk"));
        signals.define(Defined { width: "8", ..wire("#", "clk") });
        signals.define(wire("!", "again"));
        let taken: Vec<_> = signals.taken().iter().map(|signal| (signal.label.as_str(), signal.kind)).collect();
        let bits = |width| Kind::Levels(WaveWidth::new(width));
        assert_eq!(taken, [("clk", bits(1)), ("top.clk", bits(1)), ("top.clk~2", bits(8))]);
        assert_eq!(signals.twins().texts(), ["top.again is the same signal as clk."]);
        assert!(signals.is_whole());
    }

    #[test]
    fn what_cannot_be_shown_is_told_with_the_reason() {
        let mut signals = Signals::default();
        for (kind, width, why) in [
            ("wire", "0", "no bits"),
            ("reg", "4097", "at most 4096"),
            ("reg", "99999999999", "does not say"),
            ("port", "1", "extended"),
        ] {
            signals.define(Defined { kind, width, ..wire("!", "s") });
            let told = signals.unfit().texts().last().expect("told");
            assert!(told.contains(why), "{told}");
        }
        assert!(signals.taken().is_empty() && !signals.is_whole());
    }

    #[test]
    fn signals_past_the_most_are_counted_and_the_names_of_the_others_stay() {
        let mut signals = Signals::new(Scopes::new(BTreeSet::new()));
        for number in 0..SIGNALS_MAX + 7 {
            signals.define(wire(&number.to_string(), "s"));
        }
        assert_eq!((signals.taken().len(), signals.over().get()), (SIGNALS_MAX, 7));
        assert_eq!(signals.defined().get(), SIGNALS_MAX as u64 + 7);
    }

    #[test]
    fn a_long_name_keeps_its_first_scope_and_its_own() {
        let long = label(&format!("top.{}", "ä".repeat(LABEL_MAX)), "ready");
        assert!(long.len() <= LABEL_MAX && long.starts_with("top.") && long.ends_with("ready"), "{long}");
    }
}
