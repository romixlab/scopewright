//! The signals that a file defines: those that are taken in, and what is said of the others.

use crate::scopes::Scopes;
use crate::time::Step;
use std::collections::BTreeMap;
use sw_items::wave::{WAVE_PLANE_MAX, WaveWidth};
use ww_si::units::Item;
use ww_si::{Bytes, Count};
use ww_tape::bank::{BANK_SIGNALS_MAX, BANK_WIRES_MAX, SIGNAL_WIDTH_MAX};

/// Most signals that are taken in at once as a track each: real numbers, texts and events, and every signal of a file whose
/// times may lie between two nanoseconds.
pub const SIGNALS_MAX: usize = 1_000;
/// Most bits of a signal that is a track of its own.
const ITEM_WIDTH_MAX: WaveWidth = WaveWidth::new(WAVE_PLANE_MAX as u32 * 8);
/// Most bytes that the definition of the bank may have. What a reader finds is one message of at most 4 MiB, and the other
/// tracks, the list of scopes and the notes need the rest.
const BANK_BYTES_MAX: Bytes<u64> = Bytes::new(5 << 19);
/// The bytes of a signal in that definition beside its texts, at most.
const SIGNAL_BYTES: Bytes<u64> = Bytes::new(32);
/// Most banks of a file. A bank has room for 256 signals of the widest, and each bit of it takes memory while it is read.
pub const BANKS_MAX: usize = 4;
const _: () = assert!(
    BANK_BYTES_MAX.get() / SIGNAL_BYTES.get() < BANK_SIGNALS_MAX as u64,
    "the bytes of the definition end before the signals of a bank do"
);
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

/// Where a signal stands in the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    /// Its own name, `pc[7:0]`.
    pub own: String,
    /// The place of its scope; `None` outside of every scope.
    pub(crate) scope: Option<usize>,
}

/// A signal that is taken in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signal {
    /// Its name with the scopes around it, `top.cpu.pc[7:0]`, which no other has.
    pub label: String,
    /// The same in two parts.
    pub name: Name,
    /// What the file says it is: `wire`, `reg`.
    pub type_name: String,
    /// What it has.
    pub kind: Kind,
    /// The place of its bank among those of the file, where its levels go into one.
    pub bank: usize,
}

/// A further name of a signal.
#[derive(Debug, Clone)]
pub(crate) struct Twin {
    /// The place of the signal among those taken in.
    pub(crate) signal: usize,
    label: String,
    pub(crate) name: Name,
}

/// A definition as the file has it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Defined<'d> {
    /// What tells a number, a text and an event from levels: a word of VCD.
    pub(super) kind: &'d str,
    /// The word of the file for what it is, which a person reads.
    pub(super) type_name: &'d str,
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

/// How much of the banks and of the other tracks is used.
#[derive(Debug, Clone, Default)]
struct Used {
    /// The bytes of the definitions of all banks.
    bytes: Bytes<u64>,
    /// The place of the last bank.
    bank: usize,
    /// The bits of all its signals.
    wires: Count<Item, u64>,
    /// The signals that are a track each.
    tracks: Count<Item, u32>,
    /// A signal did not fit into the last bank, so none behind it is in one.
    is_full: bool,
}

/// The signals of a file.
#[derive(Debug, Clone, Default)]
pub struct Signals {
    /// Its scopes.
    pub scopes: Scopes,
    taken: Vec<Signal>,
    /// The place of each signal taken in, by its code.
    codes: BTreeMap<Vec<u8>, usize>,
    /// The labels there are, each with the number that the next equal one gets.
    labels: BTreeMap<String, u32>,
    used: Used,
    defined: Count<Item, u64>,
    unpicked: Count<Item, u64>,
    over: Count<Item, u64>,
    unfit: Told,
    twins: Vec<Twin>,
    /// Further names that there is no room for.
    more_twins: Count<Item, u64>,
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

    /// Takes a definition in the scope that the definitions are in, as the signal of a bank if it has levels. What does not
    /// fit the times of the file goes in [Self::settle], as the file may say its step behind its signals.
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
        let name = Name { own: defined.name.to_owned(), scope: self.scopes.place() };
        if let Some(signal) = self.codes.get(defined.code).copied() {
            return self.further(Twin { signal, label, name });
        }
        if !self.takes(kind, defined.name.len() + defined.type_name.len()) {
            return count(&mut self.over);
        }
        let unlike = unique(&label, &mut self.labels);
        // two signals of one name in a scope are told apart in the bank too
        let number = unlike.strip_prefix(&label).unwrap_or_default();
        let name = Name { own: format!("{}{number}", name.own), ..name };
        self.codes.insert(defined.code.to_vec(), self.taken.len());
        self.taken.push(Signal {
            label: unlike,
            name,
            type_name: defined.type_name.to_owned(),
            kind,
            bank: self.used.bank,
        });
    }

    /// Takes a further name of a signal.
    fn further(&mut self, twin: Twin) {
        let Some(signal) = self.taken.get(twin.signal) else { return };
        if signal.name == twin.name {
            return;
        }
        // the scope of a number or a text is none of a bank
        let is_in_last = matches!(signal.kind, Kind::Levels(_)) && signal.bank == self.used.bank;
        let scopes = if is_in_last { self.scopes.unused() } else { self.scopes.around() };
        if self.has_room(twin.name.own.len(), scopes) {
            if is_in_last {
                self.scopes.set_used();
            }
            self.twins.push(twin);
        } else {
            count(&mut self.more_twins);
        }
    }

    /// Whether a name with `texts` bytes fits into the definitions of the banks with the `scopes` that it adds. Then it is
    /// counted.
    fn has_room(&mut self, texts: usize, scopes: Bytes<u64>) -> bool {
        let own = texts as u64 + SIGNAL_BYTES.get();
        let bytes = self.used.bytes.get() + scopes.get() + own;
        let fits = bytes <= BANK_BYTES_MAX.get();
        if fits {
            self.used.bytes = Bytes::new(bytes);
        }
        fits
    }

    /// Whether there is room for a signal of `kind` with `texts` bytes of names. Then it is counted.
    fn takes(&mut self, kind: Kind, texts: usize) -> bool {
        let Kind::Levels(width) = kind else {
            let fits = (self.used.tracks.get() as usize) < SIGNALS_MAX;
            self.used.tracks = Count::new(self.used.tracks.get() + u32::from(fits));
            return fits;
        };
        if self.used.is_full {
            return false;
        }
        let mut wires = self.used.wires.get() + u64::from(width.get());
        let is_next = wires > BANK_WIRES_MAX as u64;
        if is_next {
            self.used.bank += 1;
            self.scopes.begin_bank();
            wires = u64::from(width.get());
        }
        let fits = self.used.bank < BANKS_MAX && self.has_room(texts, self.scopes.unused());
        if fits {
            self.used.wires = Count::new(wires);
            self.scopes.set_used();
        }
        self.used.is_full = !fits;
        fits
    }

    /// Ends the definitions of a file whose times count in `step`. Where they may lie between two nanoseconds, which no bank
    /// keeps, each signal is a track of its own, and there is room for fewer and narrower ones.
    pub(super) fn settle(&mut self, step: Step) {
        if !step.is_fine() {
            return;
        }
        let mut places = Vec::with_capacity(self.taken.len());
        for signal in core::mem::take(&mut self.taken) {
            let wide = match signal.kind {
                Kind::Levels(width) if width > ITEM_WIDTH_MAX => Some(width),
                _ => None,
            };
            places.push(None);
            if let Some(width) = wide {
                let why = too_wide(width.get(), ITEM_WIDTH_MAX.get());
                self.unfit.add(|| format!("{}: {why}.", signal.label));
            } else if self.taken.len() >= SIGNALS_MAX {
                count(&mut self.over);
            } else if let Some(place) = places.last_mut() {
                *place = Some(self.taken.len());
                self.taken.push(signal);
            }
        }
        let now = |place: usize| places.get(place).copied().flatten();
        let codes = core::mem::take(&mut self.codes);
        self.codes = codes.into_iter().filter_map(|(code, place)| Some((code, now(place)?))).collect();
        let twins = core::mem::take(&mut self.twins);
        self.twins = twins.into_iter().filter_map(|twin| Some(Twin { signal: now(twin.signal)?, ..twin })).collect();
    }

    /// Those that are taken in.
    pub fn taken(&self) -> &[Signal] {
        &self.taken
    }

    /// The further names of those.
    pub(crate) fn further_names(&self) -> &[Twin] {
        &self.twins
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

    /// The further names that no lane has, in a file whose times count in `step`: a track has one name, and a signal of a
    /// bank all of them.
    pub fn twins(&self, step: Step) -> Told {
        let mut told = Told::default();
        for twin in &self.twins {
            let signal = self.taken.get(twin.signal);
            let is_lane = |signal: &&Signal| !step.is_fine() && matches!(signal.kind, Kind::Levels(_));
            if let Some(signal) = signal.filter(|signal| !is_lane(signal)) {
                told.add(|| format!("{} is the same signal as {}.", twin.label, signal.label));
            }
        }
        told.count = Count::new(told.count.get().saturating_add(self.more_twins.get()));
        told
    }

    /// Whether every signal of the file has a track, so that a change of no signal is a fault of the file.
    pub(super) fn is_whole(&self) -> bool {
        let is_none = |told: &Told| told.count.get() == 0;
        self.over.get() == 0 && self.unpicked.get() == 0 && is_none(&self.unfit)
    }
}

/// Why a signal of `width` bits is not taken in where at most `most` are.
fn too_wide(width: u32, most: u32) -> String {
    format!("it has {width} bits, and at most {most} are read")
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
            Ok(width) if width > SIGNAL_WIDTH_MAX => Err(too_wide(width, SIGNAL_WIDTH_MAX)),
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
fn unique(said: &str, taken: &mut BTreeMap<String, u32>) -> String {
    let Some(mut number) = taken.get(said).copied() else {
        taken.insert(said.to_owned(), 2);
        return said.to_owned();
    };
    let mut made = format!("{said}~{number}");
    while taken.contains_key(&made) {
        number += 1;
        made = format!("{said}~{number}");
    }
    // the next one goes on from here, so a file of equal names takes no longer than another
    taken.insert(said.to_owned(), number + 1);
    taken.insert(made.clone(), 2);
    made
}

#[cfg(test)]
mod tests {
    use super::{BANK_BYTES_MAX, BANKS_MAX, Defined, Kind, LABEL_MAX, SIGNAL_BYTES, SIGNALS_MAX, Scopes, Signals, Step, WaveWidth, label};
    use std::collections::BTreeSet;

    fn wire<'d>(code: &'d str, name: &'d str) -> Defined<'d> {
        Defined {
            kind: "wire",
            type_name: "wire",
            width: "1",
            code: code.as_bytes(),
            name,
        }
    }

    /// A step below a nanosecond.
    fn fine() -> Step {
        Step::of("10 ps").expect("a step")
    }

    #[test]
    fn a_signal_has_the_name_of_its_scopes_and_no_two_have_one() {
        let mut signals = Signals::default();
        signals.define(wire("!", "clk"));
        signals.scopes.enter("module", "top");
        signals.define(wire("\"", "clk"));
        signals.define(Defined { width: "8", ..wire("#", "clk") });
        signals.define(wire("!", "again"));
        let taken: Vec<_> = signals.taken().iter().map(|signal| (signal.label.as_str(), signal.kind)).collect();
        let bits = |width| Kind::Levels(WaveWidth::new(width));
        assert_eq!(taken, [("clk", bits(1)), ("top.clk", bits(1)), ("top.clk~2", bits(8))]);
        let names: Vec<_> = signals.taken().iter().map(|signal| signal.name.own.as_str()).collect();
        assert_eq!(names, ["clk", "clk", "clk~2"], "two of one scope are told apart");
        assert_eq!(signals.twins(fine()).texts(), ["top.again is the same signal as clk."]);
        assert!(signals.twins(Step::default()).texts().is_empty(), "the bank has both names");
        assert!(signals.is_whole());
    }

    #[test]
    fn what_cannot_be_shown_is_told_with_the_reason() {
        let mut signals = Signals::default();
        for (kind, width, why) in [
            ("wire", "0", "no bits"),
            ("reg", "65536", "at most 65535"),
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
        assert_eq!((signals.taken().len(), signals.over().get()), (SIGNALS_MAX + 7, 0), "a bank has room");
        signals.settle(fine());
        assert_eq!((signals.taken().len(), signals.over().get()), (SIGNALS_MAX, 7));
        assert_eq!(signals.defined().get(), SIGNALS_MAX as u64 + 7);
        assert!(signals.find(b"999").is_some() && signals.find(b"1000").is_none());
    }

    #[test]
    fn a_signal_too_wide_for_an_item_goes_with_its_code_and_the_others_move_up() {
        let mut signals = Signals::default();
        signals.define(Defined { width: "4097", ..wire("a", "wide") });
        signals.define(wire("b", "s"));
        signals.define(wire("a", "again"));
        signals.define(wire("b", "twin"));
        signals.settle(fine());
        assert_eq!(signals.find(b"a"), None);
        assert_eq!(signals.find(b"b"), Some((0, Kind::Levels(WaveWidth::new(1)))));
        assert_eq!(signals.twins(fine()).texts(), ["twin is the same signal as s."]);
        assert!(signals.unfit().texts().iter().any(|text| text.contains("at most 4096")));
    }

    #[test]
    fn the_definition_of_a_bank_has_a_limit_and_what_is_past_it_is_counted() {
        let mut signals = Signals::default();
        let name = "n".repeat(200);
        let each = (name.len() + "wire".len()) as u64 + SIGNAL_BYTES.get();
        let fitting = usize::try_from(BANK_BYTES_MAX.get() / each).expect("it fits");
        for number in 0..fitting + 5 {
            signals.define(wire(&number.to_string(), &name));
        }
        assert_eq!((signals.taken().len(), signals.over().get()), (fitting, 5));
        signals.define(wire("short", "s"));
        assert_eq!(signals.over().get(), 6, "those taken in are the first of the file");
        signals.define(Defined { kind: "real", ..wire("real", "u") });
        assert_eq!(signals.over().get(), 6, "a number is a track of its own");
    }

    #[test]
    fn a_bank_has_no_more_wires_than_its_limit_and_the_next_one_goes_on() {
        let mut signals = Signals::default();
        signals.scopes.enter("module", "top");
        for number in 0..300 {
            signals.define(Defined { width: "65535", ..wire(&number.to_string(), "s") });
        }
        assert_eq!((signals.taken().len(), signals.over().get()), (300, 0));
        let in_bank = |bank| signals.taken().iter().filter(|signal| signal.bank == bank).count();
        assert_eq!((in_bank(0), in_bank(1)), (256, 44));
        for number in 300..256 * BANKS_MAX + 9 {
            signals.define(Defined { width: "65535", ..wire(&number.to_string(), "s") });
        }
        assert_eq!((signals.taken().len(), signals.over().get()), (256 * BANKS_MAX, 9), "and the banks have a limit");
    }

    #[test]
    fn a_long_name_keeps_its_first_scope_and_its_own() {
        let long = label(&format!("top.{}", "ä".repeat(LABEL_MAX)), "ready");
        assert!(long.len() <= LABEL_MAX && long.starts_with("top.") && long.ends_with("ready"), "{long}");
    }
}
