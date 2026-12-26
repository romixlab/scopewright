//! Who sends an item, who gets it and what it is called, for the items the app and its devices record.

use crate::pairing::Pairing;
use crate::words;
use eventfull_chart_inputs::{BusSource, Digits, Fault, Receiver, Source, When, Words};
use eventfull_core::TrackId;
use sw_describe::{Describe as _, Describers};
use sw_items::ITEMS_CRATE;
use sw_items::i2c::I2C_CALL_PATH;
use sw_items::pd::PD_MESSAGE_PATH;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};
use ww_tape::{ItemsOwned, TrackDefOwned, TypeRefOwned};
use ww_uart::MonitorChunkOwned;

/// The chunks of a watched link in [sw_uart::CHUNK_CRATE].
const MONITOR_PATH: &str = "MonitorChunk";
/// Digits of an I2C address at least, as its lane writes it.
const ADDRESS_DIGITS: usize = 2;

/// Items whose fields the app knows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Preset {
    /// I2C transactions of the app: from the host to the chip.
    I2c,
    /// Received CAN frames: from their identifier to all.
    Can,
    /// USB Power Delivery messages: between the source, the sink and the cable.
    UsbPd,
    /// What a UART received: from the board to this computer.
    Uart,
    /// Both lines of a watched UART link.
    UartLink,
}

impl Preset {
    /// Every preset.
    pub const ALL: [Self; 5] = [Self::I2c, Self::Can, Self::UsbPd, Self::Uart, Self::UartLink];

    /// Its name in a document.
    pub const fn name(self) -> &'static str {
        match self {
            Self::I2c => "i2c",
            Self::Can => "can",
            Self::UsbPd => "usb_pd",
            Self::Uart => "uart",
            Self::UartLink => "uart_link",
        }
    }

    /// The preset called `name`.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|preset| preset.name() == name)
    }

    /// The preset of the items of `def`; `None` for a type the app knows no senders of.
    pub fn of(def: &TrackDefOwned) -> Option<Self> {
        let ty = item_type(def)?;
        match (ty.krate.crate_id.as_str(), ty.path.as_str()) {
            (ITEMS_CRATE, I2C_CALL_PATH) => Some(Self::I2c),
            (ITEMS_CRATE, PD_MESSAGE_PATH) => Some(Self::UsbPd),
            (sw_can::FRAME_CRATE, sw_can::FRAME_PATH) => Some(Self::Can),
            (sw_uart::CHUNK_CRATE, sw_uart::CHUNK_PATH) => Some(Self::Uart),
            (sw_uart::CHUNK_CRATE, MONITOR_PATH) => Some(Self::UartLink),
            _ => None,
        }
    }

    /// Why the items hold no answer times; `None` where they do.
    pub(crate) const fn no_answers(self) -> Option<&'static str> {
        match self {
            Self::UsbPd | Self::UartLink => None,
            Self::I2c => Some("An I2C transaction holds its question and its answer in one item: there is no wait to read."),
            Self::Can => Some("A CAN frame does not say which frame it answers: a decoder of its protocol does."),
            Self::Uart => Some("This lane has one direction of the port. A watched link with both lines has answer times."),
        }
    }

    /// How its messages are read, and who answers whom.
    pub(crate) fn source(self, track: TrackId) -> (Source, Pairing) {
        let source = |from, to, name, fault| Source {
            track,
            from,
            to,
            name,
            id: None,
            asks: When::Never,
            answers: When::Never,
            fault,
        };
        let unnamed = || always("");
        match self {
            Self::I2c => {
                let fault = Fault { path: "outcome".to_owned(), fine: vec!["Done".to_owned()] };
                (source(always("Host"), Receiver::One(address()), unnamed(), Some(fault)), Pairing::None)
            }
            Self::Can => (source(identifier(), Receiver::All, unnamed(), None), Pairing::None),
            Self::UsbPd => {
                let fine = ["NotExpected", "Came", "Unseen"].map(str::to_owned).to_vec();
                let fault = Fault { path: "receipt".to_owned(), fine };
                (
                    source(pd_partner(false), Receiver::One(pd_partner(true)), field("kind"), Some(fault)),
                    Pairing::UsbPd,
                )
            }
            Self::Uart => (source(always("Board"), Receiver::One(always("PC")), unnamed(), None), Pairing::None),
            Self::UartLink => {
                let line = |a: &str, b: &str| renamed("line", &[("A", a), ("B", b)]);
                let ends = (line("Line A", "Line B"), Receiver::One(line("Line B", "Line A")));
                (source(ends.0, ends.1, unnamed(), None), Pairing::Turns)
            }
        }
    }

    /// Whose the time on the bus is.
    pub(crate) fn owner(self, track: TrackId) -> BusSource {
        let owner = match self {
            Self::I2c => address(),
            Self::Can => identifier(),
            Self::UsbPd => pd_partner(false),
            Self::Uart => always("Board"),
            Self::UartLink => renamed("line", &[("A", "Line A"), ("B", "Line B")]),
        };
        BusSource { track, owner }
    }

    /// Whether the items name themselves by a field, not by the words of their lane.
    pub(crate) const fn has_names(self) -> bool {
        matches!(self, Self::UsbPd)
    }

    /// What `payload` is called on an arrow, whose ends say the rest.
    pub(crate) fn words(self, payload: &[u8], (flags, digits): (u32, u8), describers: &Describers) -> Option<String> {
        let (krate, path) = match self {
            Self::I2c => (ITEMS_CRATE, I2C_CALL_PATH),
            Self::Can => (sw_can::FRAME_CRATE, sw_can::FRAME_PATH),
            Self::UsbPd => (ITEMS_CRATE, PD_MESSAGE_PATH),
            Self::Uart => (sw_uart::CHUNK_CRATE, sw_uart::CHUNK_PATH),
            Self::UartLink => return link_words(payload, (flags, digits)),
        };
        let line = describers.of(krate, path)?.describe(payload, flags, digits)?.line;
        // the arrow leads to the address
        let leads = matches!(self, Self::I2c | Self::Can);
        Some(words::name(&if leads { without_first(line) } else { line }))
    }

    /// The partner `said` as its lane writes it.
    pub(crate) fn partner(self, said: String) -> String {
        match (self, said.strip_prefix("0x")) {
            (Self::I2c, Some(digits)) => format!("0x{digits:0>ADDRESS_DIGITS$}"),
            _ => said,
        }
    }
}

/// What the chunk of a watched line in `payload` holds.
fn link_words(payload: &[u8], (flags, digits): (u32, u8)) -> Option<String> {
    let chunk = MonitorChunkOwned::from_ww_bytes_owned(payload).ok()?.chunk.to_ww_bytes_owned().ok()?;
    Some(words::name(&sw_uart::ChunkDescriber.describe(&chunk, flags, digits)?.line))
}

/// The type of the items of `def`.
pub(crate) fn item_type(def: &TrackDefOwned) -> Option<&TypeRefOwned> {
    match &def.items {
        ItemsOwned::ShrinkWrap(ty) => Some(ty),
        ItemsOwned::WireWeaver { item, .. } => item.as_ref(),
        _ => None,
    }
}

/// `line` without its first word; the whole of a line of one word.
fn without_first(line: String) -> String {
    line.split_once(' ').map_or_else(|| line.clone(), |(_, rest)| rest.to_owned())
}

fn always(words: &str) -> Words {
    Words::Always(words.to_owned())
}

/// The words at `path`.
pub(crate) fn field(path: &str) -> Words {
    renamed(path, &[])
}

/// The words at `path`, each under the name `names` has for it.
fn renamed(path: &str, names: &[(&str, &str)]) -> Words {
    let names = names.iter().map(|(said, name)| ((*said).to_owned(), (*name).to_owned())).collect();
    Words::Field { path: path.to_owned(), digits: Digits::Decimal, names }
}

/// The number at `path` in hex, as addresses are written.
fn hex(path: &str) -> Words {
    Words::Field { path: path.to_owned(), digits: Digits::Hex, names: Vec::new() }
}

/// The chip of an I2C transaction.
fn address() -> Words {
    Words::First(vec![hex("addr.Seven"), hex("addr.Ten")])
}

/// The identifier of a CAN frame.
fn identifier() -> Words {
    Words::First(vec![hex("frame.id.Standard"), hex("frame.id.Extended")])
}

/// Who sends a USB PD message, or with `to` who gets it: by its header, and by its direction where it has none, as a
/// reset.
fn pd_partner(to: bool) -> Words {
    let ends = |a: &'static str, b: &'static str| if to { b } else { a };
    Words::First(vec![
        renamed("header.sender.Port.power", &[("Source", ends("Source", "Sink")), ("Sink", ends("Sink", "Source"))]),
        renamed("header.sender", &[("PortToCable", ends("Port", "Cable")), ("CablePlug", ends("Cable", "Port"))]),
        renamed(
            "direction",
            &[
                ("Sent", ends("This port", "Other side")),
                ("Received", ends("Other side", "This port")),
            ],
        ),
    ])
}
