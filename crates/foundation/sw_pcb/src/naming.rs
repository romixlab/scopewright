//! The picture file: what a person calls the parts, pins and nets of a board, and what each carries.

use crate::error::{PcbError, Why};
use crate::place::Turn;
use crate::snapshot::{Footprint, Side, Snapshot};
use crate::source::Source;
use serde::Deserialize;
use std::collections::{BTreeSet, HashMap};
use toml::Spanned;

/// Most parts that stand out, and most patterns of parts that are hidden. Further connectors of a board without a picture
/// file are boxes.
pub const PARTS_MAX: usize = 200;
/// Most nets with a name, and most pins that differ from their net.
const NAMED_PINS_MAX: usize = 2_000;

/// How a part is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A flat body with flat pads.
    Chip,
    /// A metal shell with flat pads: a plug or a receptacle.
    Plug,
    /// Pins through the board.
    Header,
}

/// What a pin carries, which sets its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Carries {
    /// A supply.
    Power,
    /// Ground: grey, whatever happens.
    Ground,
    /// USB data.
    Data,
    /// USB Power Delivery: CC.
    Contract,
    /// The side channel of a USB-C plug (SBU).
    Sideband,
    /// Any other signal.
    #[default]
    Signal,
    /// Nothing: the board does not connect it.
    Nothing,
}

/// When a pin is live.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(from = "String")]
pub enum Live {
    /// Whenever the device answers.
    Always,
    /// While this property of the device is on: `plug.vbus`.
    With(String),
}

/// How a property of a device stands, as far as a pin shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lit {
    /// Off, free, or not read yet.
    Off,
    /// On, or in use.
    On,
    /// Switched off by a fault.
    Fault,
}

impl From<String> for Live {
    fn from(value: String) -> Self {
        if value == "always" { Self::Always } else { Self::With(value) }
    }
}

/// The picture file as it is written. A key it does not know is a slip of the pen, so it is refused.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    #[serde(rename = "format")]
    _format: u32,
    name: String,
    #[serde(default)]
    about: String,
    #[serde(default)]
    side: Side,
    turn: Option<Spanned<u16>>,
    #[serde(default)]
    hide: Vec<Spanned<String>>,
    #[serde(default, rename = "part")]
    parts: Vec<PartName>,
    #[serde(default, rename = "net")]
    nets: Vec<NetName>,
    #[serde(default, rename = "pin")]
    pins: Vec<PinName>,
}

impl Written {
    /// Whether it names and hides no more than such a file may.
    fn check_counts(&self, source: Source<'_>) -> Result<(), PcbError> {
        source.at_most(self.parts.len(), PARTS_MAX, "named parts")?;
        source.at_most(self.hide.len(), PARTS_MAX, "hidden parts")?;
        source.at_most(self.nets.len(), NAMED_PINS_MAX, "named nets")?;
        source.at_most(self.pins.len(), NAMED_PINS_MAX, "named pins")
    }
}

/// A part that stands out.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PartName {
    #[serde(rename = "ref")]
    pub(crate) reference: Spanned<String>,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) about: String,
    pub(crate) kind: Option<Kind>,
}

/// What the pins on a net are called and carry.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NetName {
    net: Spanned<String>,
    name: Option<String>,
    about: Option<String>,
    carries: Option<Carries>,
    value: Option<Live>,
}

/// What one pin is called and carries where its net does not tell it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PinName {
    part: Spanned<String>,
    number: Spanned<String>,
    name: Option<String>,
    about: Option<String>,
    carries: Option<Carries>,
    value: Option<Live>,
}

/// What is told of a net or of a pin.
#[derive(Default)]
pub(crate) struct Said {
    pub(crate) name: Option<String>,
    pub(crate) about: Option<String>,
    pub(crate) carries: Option<Carries>,
    pub(crate) value: Option<Live>,
}

impl Said {
    /// It, with what `net` tells where it is silent.
    fn or(&self, net: Option<&Self>) -> Self {
        Self {
            name: self.name.as_ref().or(net.and_then(|net| net.name.as_ref())).cloned(),
            about: self.about.as_ref().or(net.and_then(|net| net.about.as_ref())).cloned(),
            carries: self.carries.or(net.and_then(|net| net.carries)),
            value: self.value.as_ref().or(net.and_then(|net| net.value.as_ref())).cloned(),
        }
    }
}

/// The names of a board, all of them checked against its snapshot.
pub(crate) struct Naming {
    pub(crate) name: String,
    pub(crate) about: String,
    pub(crate) side: Side,
    pub(crate) turn: Turn,
    pub(crate) parts: Vec<PartName>,
    hide: Vec<String>,
    nets: HashMap<String, Said>,
    /// By part and number.
    pins: HashMap<(String, String), Said>,
}

/// Reads the picture file `source` of the board `snapshot`.
pub(crate) fn read(source: Source<'_>, snapshot: &Snapshot) -> Result<Naming, PcbError> {
    let written: Written = source.parse()?;
    written.check_counts(source)?;
    let turn = match &written.turn {
        Some(degrees) => Turn::of(*degrees.get_ref()).ok_or_else(|| source.refuse(&degrees.span(), Why::BadTurn))?,
        None => Turn::default(),
    };
    let board = Board::of(snapshot);
    board.check_parts(source, &written)?;
    Ok(Naming {
        turn,
        nets: board.nets(source, written.nets)?,
        pins: board.pins(source, written.pins)?,
        name: written.name,
        about: written.about,
        side: written.side,
        parts: written.parts,
        hide: written.hide.into_iter().map(Spanned::into_inner).collect(),
    })
}

impl Naming {
    /// Whether the part `reference` is not drawn.
    pub(crate) fn hides(&self, reference: &str) -> bool {
        self.hide.iter().any(|pattern| is_like(reference, pattern))
    }

    /// What is told of the pin `number` of `part`, which is on `net`.
    pub(crate) fn pin(&self, part: &str, number: &str, net: Option<&str>) -> Said {
        let net = net.and_then(|net| self.nets.get(net));
        let own = self.pins.get(&(part.to_owned(), number.to_owned()));
        own.map_or_else(|| Said::default().or(net), |own| own.or(net))
    }
}

/// Whether `reference` is `pattern`, whose star at the end stands for any rest.
fn is_like(reference: &str, pattern: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(start) => reference.starts_with(start),
        None => reference == pattern,
    }
}

/// What there is on a board to name.
struct Board<'a> {
    parts: HashMap<&'a str, &'a Footprint>,
    nets: BTreeSet<&'a str>,
}

impl<'a> Board<'a> {
    fn of(snapshot: &'a Snapshot) -> Self {
        let parts = snapshot.footprints.iter();
        let nets = snapshot.footprints.iter().flat_map(|part| &part.pads).filter_map(|pad| pad.net.as_deref());
        Self {
            parts: parts.map(|part| (part.reference.get_ref().as_str(), part)).collect(),
            nets: nets.collect(),
        }
    }

    fn part(&self, source: Source<'_>, reference: &Spanned<String>) -> Result<&'a Footprint, PcbError> {
        let part = self.parts.get(reference.get_ref().as_str()).copied();
        part.ok_or_else(|| source.refuse(&reference.span(), Why::NoPart { part: reference.get_ref().clone() }))
    }

    /// Whether the parts that stand out and those that are hidden are there, on the side that is shown.
    fn check_parts(&self, source: Source<'_>, written: &Written) -> Result<(), PcbError> {
        let mut seen = BTreeSet::new();
        for named in &written.parts {
            let refuse = |why| Err(source.refuse(&named.reference.span(), why));
            let name = named.reference.get_ref();
            let part = self.part(source, &named.reference)?;
            if part.side != written.side {
                return refuse(Why::OtherSide { part: name.clone() });
            }
            if part.corners().is_none() {
                return refuse(Why::BadShape { what: "the part" });
            }
            if !seen.insert(name) {
                return refuse(Why::Twice { name: name.clone() });
            }
        }
        for pattern in &written.hide {
            if !self.parts.keys().any(|part| is_like(part, pattern.get_ref())) {
                let part = pattern.get_ref().clone();
                return Err(source.refuse(&pattern.span(), Why::NoPart { part }));
            }
        }
        Ok(())
    }

    fn nets(&self, source: Source<'_>, written: Vec<NetName>) -> Result<HashMap<String, Said>, PcbError> {
        let mut nets = HashMap::new();
        for NetName { net, name, about, carries, value } in written {
            let span = net.span();
            let net = net.into_inner();
            if !self.nets.contains(net.as_str()) {
                return Err(source.refuse(&span, Why::NoNet { net }));
            }
            if nets.contains_key(&net) {
                return Err(source.refuse(&span, Why::Twice { name: net }));
            }
            nets.insert(net, Said { name, about, carries, value });
        }
        Ok(nets)
    }

    fn pins(&self, source: Source<'_>, written: Vec<PinName>) -> Result<HashMap<(String, String), Said>, PcbError> {
        let mut pins = HashMap::new();
        for PinName { part, number, name, about, carries, value } in written {
            let pads = &self.part(source, &part)?.pads;
            let span = number.span();
            let (part, number) = (part.into_inner(), number.into_inner());
            if !pads.iter().any(|pad| pad.number.as_ref() == Some(&number)) {
                return Err(source.refuse(&span, Why::NoPin { part, number }));
            }
            let twice = Why::Twice { name: format!("{part} pin {number}") };
            if pins.insert((part, number), Said { name, about, carries, value }).is_some() {
                return Err(source.refuse(&span, twice));
            }
        }
        Ok(pins)
    }
}
