//! What the helper can be asked for: a closed list, checked on both sides.

use core::fmt;
use core::str::FromStr;
use std::ffi::OsString;
use ww_si::Bytes;

/// Most sources of one capture.
pub const SOURCES_MAX: usize = 16;
/// Most bytes kept of a packet: what an item of a track holds.
pub const SNAP_MAX: Bytes<u32> = Bytes::new(262_144);
/// Most memory the kernel holds packets in, for each source.
pub const BUFFER_MAX: Bytes<u32> = Bytes::new(256 << 20);
/// Most steps of a filter. The kernel takes 4096, and the helper puts a few of its own in front.
pub const STEPS_MAX: usize = 4_000;
/// Longest name of a card, in bytes, as the kernel has it.
const NAME_MAX: usize = 15;

/// A capture as the helper takes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    /// Where the packets come from, in the order of the interfaces the capture tells of: 1 to [`SOURCES_MAX`].
    pub sources: Vec<Source>,
    /// Bytes kept of a packet, 1 to [`SNAP_MAX`].
    pub snap: Bytes<u32>,
    /// Memory the kernel holds packets in until they are read, for each source; 1 to [`BUFFER_MAX`].
    pub buffer: Bytes<u32>,
    /// What the kernel lets through of a card's packets; everything without one.
    pub filter: Option<Vec<FilterStep>>,
    /// Which clock tells the times.
    pub times: Times,
    /// Which packets of a card are taken.
    pub reach: Reach,
}

/// Which packets a card hands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reach {
    /// What this PC sends, and what is for it.
    #[default]
    Own,
    /// Every packet on the wire, also those for other computers (promiscuous mode).
    All,
}

/// Where packets come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    /// A network card, or anything else the kernel treats as one: loopback, a CAN bus, a tunnel.
    Card(CardName),
    /// The USB bus of this number. 0 is every bus.
    Usb(u16),
}

/// The name of a network card: 1 to 15 bytes, none of them a space, a slash, or a control character.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CardName(String);

/// One instruction of a classic BPF program. The kernel checks the program before it takes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilterStep {
    /// What it does.
    pub code: u16,
    /// Steps to skip where it is true.
    pub jump_true: u8,
    /// Steps to skip where it is false.
    pub jump_false: u8,
    /// The number it works with.
    pub value: u32,
}

/// Which clock tells when a packet came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Times {
    /// The kernel's, as it took the packet from the card.
    #[default]
    Kernel,
    /// The card's own, where the system has turned that on. It may differ from the kernel's by any amount.
    Card,
}

/// Why arguments are no [`Request`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequestError {
    /// An argument that is not in the list.
    Unknown,
    /// An argument has no value behind it.
    NoValue(&'static str),
    /// An argument has a value it cannot have.
    BadValue(&'static str),
    /// An argument that may stand once stands twice.
    Twice(&'static str),
    /// There is no source.
    NoSource,
    /// There are more than [`SOURCES_MAX`] sources.
    TooManySources,
}

const CARD: &str = "--card";
const USB: &str = "--usb";
const SNAP: &str = "--snap";
const BUFFER: &str = "--buffer";
const FILTER: &str = "--filter";
const TIMES: &str = "--times";
const REACH: &str = "--reach";

impl Request {
    /// The whole packets of `sources`, by the kernel's clock, with a buffer of 64 MiB each.
    pub fn new(sources: Vec<Source>) -> Self {
        Self {
            sources,
            snap: SNAP_MAX,
            buffer: Bytes::new(64 << 20),
            filter: None,
            times: Times::Kernel,
            reach: Reach::Own,
        }
    }

    /// The helper's arguments, without its name.
    pub fn to_args(&self) -> Vec<String> {
        let mut args = Vec::new();
        let mut put = |name: &str, value: String| args.extend([name.to_owned(), value]);
        for source in &self.sources {
            match source {
                Source::Card(name) => put(CARD, name.0.clone()),
                Source::Usb(bus) => put(USB, bus.to_string()),
            }
        }
        put(SNAP, self.snap.get().to_string());
        put(BUFFER, self.buffer.get().to_string());
        if let Some(filter) = &self.filter {
            put(FILTER, filter.iter().map(FilterStep::to_string).collect::<Vec<_>>().join(","));
        }
        put(TIMES, if self.times == Times::Card { "card" } else { "kernel" }.to_owned());
        put(REACH, if self.reach == Reach::All { "all" } else { "own" }.to_owned());
        args
    }

    /// What `args`, without the program's name, ask for.
    ///
    /// # Errors
    ///
    /// Anything that [`Self::to_args`] would not write of a request within its limits.
    pub fn from_args(args: impl IntoIterator<Item = OsString>) -> Result<Self, RequestError> {
        let mut args = args.into_iter();
        let mut given = Given::default();
        while let Some(name) = args.next() {
            let name = [CARD, USB, SNAP, BUFFER, FILTER, TIMES, REACH].into_iter().find(|known| name == *known);
            let name = name.ok_or(RequestError::Unknown)?;
            let value = args.next().ok_or(RequestError::NoValue(name))?;
            let value = value.to_str().ok_or(RequestError::BadValue(name))?;
            given.take(name, value)?;
            if given.sources.len() > SOURCES_MAX {
                return Err(RequestError::TooManySources);
            }
        }
        given.request()
    }
}

/// The arguments read so far.
#[derive(Default)]
struct Given {
    sources: Vec<Source>,
    snap: Option<Bytes<u32>>,
    buffer: Option<Bytes<u32>>,
    filter: Option<Vec<FilterStep>>,
    times: Option<Times>,
    reach: Option<Reach>,
}

impl Given {
    /// Takes the argument `name`, one of the list, with its `value`.
    fn take(&mut self, name: &'static str, value: &str) -> Result<(), RequestError> {
        match name {
            CARD => read(name, value).map(|card| self.sources.push(Source::Card(card))),
            USB => read(name, value).map(|bus| self.sources.push(Source::Usb(bus))),
            SNAP => once(name, &mut self.snap, size(name, value, SNAP_MAX)),
            BUFFER => once(name, &mut self.buffer, size(name, value, BUFFER_MAX)),
            FILTER => once(name, &mut self.filter, steps(value)),
            TIMES => once(name, &mut self.times, value.parse()),
            _ => once(name, &mut self.reach, value.parse()),
        }
    }

    /// The request they make. What was not named is as usual.
    fn request(self) -> Result<Request, RequestError> {
        if self.sources.is_empty() {
            return Err(RequestError::NoSource);
        }
        let usual = Request::new(self.sources);
        Ok(Request {
            snap: self.snap.unwrap_or(usual.snap),
            buffer: self.buffer.unwrap_or(usual.buffer),
            times: self.times.unwrap_or_default(),
            reach: self.reach.unwrap_or_default(),
            filter: self.filter,
            ..usual
        })
    }
}

/// The value of argument `name`.
fn read<T: FromStr>(name: &'static str, value: &str) -> Result<T, RequestError> {
    value.parse().ok().ok_or(RequestError::BadValue(name))
}

/// The size `value` of argument `name`, 1 to `max`.
fn size(name: &'static str, value: &str, max: Bytes<u32>) -> Result<Bytes<u32>, RequestError> {
    let size = Bytes::new(read(name, value)?);
    if size.get() == 0 || size > max {
        return Err(RequestError::BadValue(name));
    }
    Ok(size)
}

/// The steps of a filter: 1 to [`STEPS_MAX`].
fn steps(text: &str) -> Result<Vec<FilterStep>, RequestError> {
    // one more than there may be, so that a long text is not read to its end
    let steps: Vec<_> = text.split(',').take(STEPS_MAX + 1).map(|step| read(FILTER, step)).collect::<Result<_, _>>()?;
    if steps.len() > STEPS_MAX {
        return Err(RequestError::BadValue(FILTER));
    }
    Ok(steps)
}

/// Puts the `value` that was read in `place`, which must be empty.
fn once<T>(name: &'static str, place: &mut Option<T>, value: Result<T, RequestError>) -> Result<(), RequestError> {
    if place.replace(value?).is_some() {
        return Err(RequestError::Twice(name));
    }
    Ok(())
}

impl Source {
    /// The source that a setting names `id`: `eth0`, or `usb:1` for a USB bus. No card's name has a colon.
    pub fn of_id(id: &str) -> Option<Self> {
        match id.strip_prefix("usb:") {
            Some(bus) => bus.parse().ok().map(Self::Usb).filter(|source| source.id() == id),
            None => CardName::new(id).map(Self::Card),
        }
    }

    /// Its name in a setting.
    pub fn id(&self) -> String {
        match self {
            Self::Card(name) => name.0.clone(),
            Self::Usb(bus) => format!("usb:{bus}"),
        }
    }
}

impl CardName {
    /// `name`, where a card may be called so.
    pub fn new(name: &str) -> Option<Self> {
        let fits = (1..=NAME_MAX).contains(&name.len()) && !matches!(name, "." | "..");
        let is_plain = |letter: char| !letter.is_whitespace() && !letter.is_control() && !matches!(letter, '/' | ':');
        (fits && name.chars().all(is_plain)).then(|| Self(name.to_owned()))
    }

    /// It as text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for CardName {
    type Err = RequestError;

    fn from_str(name: &str) -> Result<Self, RequestError> {
        Self::new(name).ok_or(RequestError::BadValue(CARD))
    }
}

impl FromStr for Times {
    type Err = RequestError;

    fn from_str(name: &str) -> Result<Self, RequestError> {
        match name {
            "kernel" => Ok(Self::Kernel),
            "card" => Ok(Self::Card),
            _ => Err(RequestError::BadValue(TIMES)),
        }
    }
}

impl FromStr for Reach {
    type Err = RequestError;

    fn from_str(name: &str) -> Result<Self, RequestError> {
        match name {
            "own" => Ok(Self::Own),
            "all" => Ok(Self::All),
            _ => Err(RequestError::BadValue(REACH)),
        }
    }
}

impl fmt::Display for FilterStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}:{}", self.code, self.jump_true, self.jump_false, self.value)
    }
}

impl FromStr for FilterStep {
    type Err = RequestError;

    fn from_str(text: &str) -> Result<Self, RequestError> {
        let mut parts = text.split(':');
        let mut next = || parts.next().ok_or(RequestError::BadValue(FILTER));
        let step = Self {
            code: read(FILTER, next()?)?,
            jump_true: read(FILTER, next()?)?,
            jump_false: read(FILTER, next()?)?,
            value: read(FILTER, next()?)?,
        };
        if parts.next().is_some() {
            return Err(RequestError::BadValue(FILTER));
        }
        Ok(step)
    }
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown => f.write_str("an argument is not known"),
            Self::NoValue(name) => write!(f, "{name} has no value"),
            Self::BadValue(name) => write!(f, "the value of {name} is not allowed"),
            Self::Twice(name) => write!(f, "{name} stands twice"),
            Self::NoSource => f.write_str("no source is named"),
            Self::TooManySources => write!(f, "more than {SOURCES_MAX} sources are named"),
        }
    }
}

impl core::error::Error for RequestError {}
