//! What a decoder is: its name, its inputs and outputs, its parameters.

use crate::Decoder;
use alloc::borrow::Cow;
use alloc::boxed::Box;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use sw_items::ItemCrate;
use ww_si::Count;
use ww_si::units::Item;

/// The type of the items of a track: the crate that defines it and its path there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemType {
    /// The id of the crate: `sw_items`.
    pub krate: Cow<'static, str>,
    /// The type's path in the crate: `I2cCall`.
    pub path: Cow<'static, str>,
    /// The crate itself, which the type of every output needs: its track names the crate's version and wire line, and its
    /// run carries the definitions. An input is found by the names alone.
    pub defined: Option<&'static ItemCrate>,
}

impl ItemType {
    /// The type at `path` in a crate called `krate`, both fixed at build time: for an input.
    pub const fn linked(krate: &'static str, path: &'static str) -> Self {
        Self {
            krate: Cow::Borrowed(krate),
            path: Cow::Borrowed(path),
            defined: None,
        }
    }

    /// The type at `path` in `krate`, which a decoder may write.
    pub const fn of(krate: &'static ItemCrate, path: &'static str) -> Self {
        Self {
            krate: Cow::Borrowed(krate.version.crate_id),
            path: Cow::Borrowed(path),
            defined: Some(krate),
        }
    }
}

/// How the items of an output lie on its track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Shape {
    /// Each item has its own span: a message.
    #[default]
    Spans,
    /// Each item is a value that holds until the next one: a signal. [Output::unknown_from](crate::Output::unknown_from)
    /// ends it without a next one.
    Held,
}

/// An input or an output of a decoder: one track.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    /// Its name: `transactions`.
    pub name: Cow<'static, str>,
    /// The type of its items.
    pub item: ItemType,
    /// How its items lie on the track the host makes; it says nothing of an input.
    pub shape: Shape,
}

impl Port {
    /// The port `name` of items of type `item`, its name fixed at build time.
    pub const fn linked(name: &'static str, item: ItemType) -> Self {
        Self { name: Cow::Borrowed(name), item, shape: Shape::Spans }
    }

    /// The output `name` of values of type `item`, each held until the next.
    pub const fn held(name: Cow<'static, str>, item: ItemType) -> Self {
        Self { name, item, shape: Shape::Held }
    }
}

/// Which outputs of a decoder the host gives a lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lanes {
    /// Every one, as soon as it is attached.
    Every,
    /// Each once it holds an item. The others stay on the list of tracks.
    WithItems,
}

/// What the library lists of a decoder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    /// Its id, kept in projects: `usb-pd`.
    pub id: Cow<'static, str>,
    /// Its name: `USB Power Delivery`.
    pub name: Cow<'static, str>,
    /// What it decodes, as a sentence.
    pub description: Cow<'static, str>,
    /// The tracks it reads.
    pub inputs: Cow<'static, [Port]>,
    /// The tracks it writes.
    pub outputs: Cow<'static, [Port]>,
    /// The logic lines it reads, for a decoder of lines: its one input then takes them all, in this order. Empty for any
    /// other.
    pub lines: &'static [Line],
}

impl About {
    /// The decoder `id`, called `name`, all of it fixed at build time; `inputs` and `outputs` are its tracks.
    pub const fn linked(
        (id, name): (&'static str, &'static str),
        description: &'static str,
        (inputs, outputs): (&'static [Port], &'static [Port]),
    ) -> Self {
        Self {
            id: Cow::Borrowed(id),
            name: Cow::Borrowed(name),
            description: Cow::Borrowed(description),
            inputs: Cow::Borrowed(inputs),
            outputs: Cow::Borrowed(outputs),
            lines: &[],
        }
    }

    /// Those of a decoder that reads `lines`, at most 64: whoever attaches it names a channel of a track for each.
    ///
    /// # Panics
    ///
    /// At compile time for a linked decoder: when there are more lines, or its inputs are not one.
    #[must_use]
    pub const fn reading_lines(mut self, lines: &'static [Line]) -> Self {
        assert!(lines.len() <= LINES_MAX, "a decoder reads at most 64 lines");
        assert!(matches!(self.inputs, Cow::Borrowed([_])), "a decoder of lines has one input");
        self.lines = lines;
        self
    }
}

/// Most lines a decoder reads.
pub const LINES_MAX: usize = 64;

/// A logic line a decoder reads (DEC-8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Line {
    /// Its name: `sck`.
    pub name: &'static str,
    /// What it is, in a few words.
    pub description: &'static str,
    /// Whether the decoder reads nothing without it.
    pub needed: bool,
}

/// The parameters a decoder takes: a type of the decoder's own crate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Params {
    /// The hash of the type, given back with the parameters.
    pub hash: [u8; 8],
    /// The wire_weaver model of the type, to edit the parameters and to turn JSON into their bytes.
    pub model: Vec<u8>,
    /// The parameters a new decoder starts with, in shrink_wrap bytes.
    pub initial: Vec<u8>,
}

/// The parameters of a decoder that takes none.
pub fn no_params() -> Params {
    Params::default()
}

/// The parameters given to a decoder are no value of its type, or one it cannot work with, with the reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadParams(pub String);

impl fmt::Display for BadParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the decoder does not take these parameters: {}", self.0)
    }
}

impl core::error::Error for BadParams {}

/// Makes the decoders of a kind made while the app runs, such as one written as a script.
pub trait MakeDecoder: Send + Sync {
    /// The parameters it takes.
    fn params(&self) -> Params;

    /// A new decoder with the parameters `params`, in shrink_wrap bytes; those of [Params::initial] always work.
    ///
    /// # Errors
    ///
    /// [BadParams] when it does not take them, or cannot start with them.
    fn make(&self, params: &[u8]) -> Result<Box<dyn Decoder>, BadParams>;
}

/// Makes a decoder with the parameters given, in shrink_wrap bytes.
type Make = fn(params: &[u8]) -> Result<Box<dyn Decoder>, BadParams>;

/// What makes the decoders of a kind.
#[derive(Clone)]
enum Maker {
    Linked { params: fn() -> Params, make: Make },
    Made(Arc<dyn MakeDecoder>),
}

/// A kind of decoder: one its crate exports, a `pub static DECODER` each, or one made while the app runs.
#[derive(Clone)]
pub struct DecoderKind {
    /// What it is.
    pub about: About,
    /// Which of its outputs have a lane.
    pub lanes: Lanes,
    maker: Maker,
}

impl DecoderKind {
    /// A kind built into the app: `make` makes a decoder with the parameters given, in shrink_wrap bytes, and takes
    /// those of [Params::initial] always.
    pub const fn linked(about: About, params: fn() -> Params, make: Make) -> Self {
        Self {
            about,
            lanes: Lanes::Every,
            maker: Maker::Linked { params, make },
        }
    }

    /// A kind made while the app runs, its decoders made by `maker`. No worker process has it.
    pub fn made(about: About, maker: Arc<dyn MakeDecoder>) -> Self {
        Self {
            about,
            lanes: Lanes::Every,
            maker: Maker::Made(maker),
        }
    }

    /// This kind, an output of which has a lane once it holds an item: for a decoder with an output for each thing it may
    /// find, of which most inputs hold a few.
    #[must_use]
    pub const fn showing_found(mut self) -> Self {
        self.lanes = Lanes::WithItems;
        self
    }

    /// Whether it is built into the app, so a worker process of the same build has it too.
    pub const fn is_linked(&self) -> bool {
        matches!(self.maker, Maker::Linked { .. })
    }

    /// The parameters it takes.
    pub fn params(&self) -> Params {
        match &self.maker {
            Maker::Linked { params, .. } => params(),
            Maker::Made(maker) => maker.params(),
        }
    }

    /// A new decoder with the parameters `params`, in shrink_wrap bytes; those of [Params::initial] always work.
    ///
    /// # Errors
    ///
    /// [BadParams] when it does not take them.
    pub fn make(&self, params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        match &self.maker {
            Maker::Linked { make, .. } => make(params),
            Maker::Made(maker) => maker.make(params),
        }
    }
}

impl fmt::Debug for DecoderKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DecoderKind").field("about", &self.about).finish_non_exhaustive()
    }
}

/// A file of a project a decoder is made from, and what of it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeFile<'a> {
    /// The file's name, which names the decoder: `engine.dbc`.
    pub name: &'a str,
    /// What the file holds.
    pub bytes: &'a [u8],
    /// The values that get a lane of their own, each as the file's format names one: `Engine.Speed`.
    pub lanes: &'a [&'a str],
}

/// Makes decoders from files of one format, a `pub static` of the format's crate. The host finds it by the extension, so
/// nothing between names the decoder's crate.
#[derive(Debug, Clone, Copy)]
pub struct FileDecoder {
    /// The extension of its files, in small letters: `dbc`.
    pub extension: &'static str,
    /// Makes the kind that decodes with a file. Mistakes in the file cost what they stand in alone.
    pub make: fn(&DecodeFile<'_>) -> Result<DecoderKind, BadFile>,
}

/// No decoder can be made from a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BadFile {
    /// Nothing in it could be read.
    Nothing,
    /// It has no value of this name.
    NoLane(String),
    /// More lanes are asked for than a decoder may have, this many.
    TooManyLanes(Count<Item, u16>),
}

impl fmt::Display for BadFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => f.write_str("nothing in the file could be read"),
            Self::NoLane(name) => write!(f, "the file has no {name}"),
            Self::TooManyLanes(max) => write!(f, "a decoder shows at most {} values as lanes", max.get()),
        }
    }
}

impl core::error::Error for BadFile {}
