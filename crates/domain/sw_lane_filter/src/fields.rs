//! What the items of a track offer a filter: the names of their fields with what each holds, and the languages they take.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use sw_capture::eventfull_store::StoreError;
use sw_capture_api::TrackKind;
use sw_dbc::{Database, Message, Signal, lane_name};
use sw_filter::{Filter, FilterError, Kind, Named, Names};
use sw_net::PacketNames;
use sw_reader::{ColumnKind, ItemColumns};
use sw_script::Language;
use sw_track_reads::Opened;
use ww_si::units::Item;
use ww_si::{Bytes, Count};

/// The first items of a track that are read for the names of its fields, where its type does not declare them.
const NAMED_ITEMS_MAX: Count<Item, u64> = Count::new(4096);
/// Most names of a track whose type does not declare them.
const NAMES_MAX: usize = 1024;

/// Why a track takes no filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotFilterable {
    /// It holds samples.
    Series,
    /// It holds the cells of a grid, such as a spectrogram.
    Grid,
    /// It is a bank of digital signals, each with a row or a lane of its own.
    Bank,
    /// Its items are bytes that nothing describes.
    Untyped,
    /// Its lane has no items of a recording, such as one of clips.
    NoRun,
}

impl core::fmt::Display for NotFilterable {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Series => "a series of samples takes no filter yet: it will take a condition on its numbers",
            Self::Grid => "a lane of many cells, such as a spectrogram, takes no filter",
            Self::Bank => "digital signals take no filter: each has a row or a lane of its own, which can be hidden",
            Self::Untyped => "nothing names the fields of these items, so there is nothing to filter by",
            Self::NoRun => "the lane holds no recorded items: what can be edited by hand takes no filter",
        })
    }
}

impl core::error::Error for NotFilterable {}

/// A name a filter may use.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    /// The name, as a text writes it.
    pub name: String,
    /// What it holds and in which unit, for a person.
    pub about: String,
    /// What it is compared as.
    pub named: Named,
}

impl Offered {
    /// A field that reads as a number in `unit`, which has no prefix; empty for a plain number.
    #[must_use]
    pub fn number(name: &str, unit: &str) -> Self {
        let about = if unit.is_empty() {
            "A number".to_owned()
        } else {
            format!("A number, in {unit}")
        };
        field(name, &about, Kind::Real)
    }

    /// A field that is a yes or no.
    #[must_use]
    pub fn flag(name: &str) -> Self {
        field(name, "true or false", Kind::Flag)
    }
}

/// What the items of a track offer a filter.
#[derive(Clone, Debug)]
pub struct Fields {
    pub(crate) of: Of,
    offered: Vec<Offered>,
}

/// The analysis that makes a track of what a filter matches.
#[derive(Clone, Debug, PartialEq)]
pub enum Keep {
    /// A lane of packets, by this filter of the Packets panel.
    Packets(String),
    /// A filter track, by the range of one field.
    Range {
        /// The name of the field.
        field: String,
        /// A number passes only over this; `None`: no lower bound.
        above: Option<f64>,
        /// A number passes only under this; `None`: no upper bound.
        below: Option<f64>,
    },
}

/// How the fields of an item are read.
#[derive(Clone, Debug)]
pub(crate) enum Of {
    /// Captured packets, by the dissectors.
    Packets,
    /// Received CAN frames, with the file that names their signals.
    Can(Option<Arc<Database>>),
    /// The columns of the type.
    Columns(ItemColumns),
    /// As the describer tells each item: the type declares nothing.
    Told,
    /// By their paths, as the analysis that makes a filter track reads them: no item is judged here.
    Numbers,
}

/// A filter as the items of a track are asked it.
#[derive(Clone, Debug)]
pub(crate) enum Rule {
    Packets(sw_net::Filter),
    Items(Filter),
}

impl Rule {
    /// Whether the scripts' language works out a part of it for some items.
    pub(crate) const fn is_slow(&self) -> bool {
        match self {
            Self::Packets(filter) => filter.is_slow(),
            Self::Items(filter) => filter.is_slow(),
        }
    }
}

impl Fields {
    /// What the track `opened` offers; `database` names the signals of its frames where it is a CAN bus.
    ///
    /// # Errors
    ///
    /// Why it takes no filter; a [StoreError] when its first items do not read.
    pub fn of(opened: &Opened<'_>, database: Option<Arc<Database>>) -> Result<Result<Self, NotFilterable>, StoreError> {
        if let Some(why) = Self::without_items(opened) {
            return Ok(Err(why));
        }
        if Self::has_database(opened) {
            return Ok(Ok(Self::can(database)));
        }
        if let Some(kind) = opened.decoder.kind() {
            if (kind.krate, kind.path) == (sw_net_items::ITEMS_CRATE, sw_net_items::FRAME_PATH) {
                return Ok(Ok(Self::packets()));
            }
        }
        let columns = opened.decoder.fields();
        if columns.is_declared() {
            return Ok(Ok(Self::columns(columns)));
        }
        if columns.columns().is_empty() {
            return Ok(Err(NotFilterable::Untyped));
        }
        Ok(Ok(Self { of: Of::Told, offered: told_names(opened)? }))
    }

    /// Why `opened` takes no filter, where it holds no items to ask.
    fn without_items(opened: &Opened<'_>) -> Option<NotFilterable> {
        match opened.info.kind {
            TrackKind::Series => Some(NotFilterable::Series),
            TrackKind::Grid => Some(NotFilterable::Grid),
            _ if opened.reader.is_bank() => Some(NotFilterable::Bank),
            // a series a run keeps under another kind has no numbered items
            _ => opened.reader.numbers().is_none().then_some(NotFilterable::Series),
        }
    }

    /// Whether a DBC file may name more fields of `opened`: it holds received CAN frames.
    #[must_use]
    pub fn has_database(opened: &Opened<'_>) -> bool {
        opened
            .decoder
            .kind()
            .is_some_and(|kind| (kind.krate, kind.path) == (sw_can::FRAME_CRATE, sw_can::FRAME_PATH))
    }

    /// What packets offer.
    #[must_use]
    pub fn packets() -> Self {
        let mut offered: Vec<Offered> = Vec::new();
        for field in sw_net::fields().into_inner() {
            for name in [field.name.as_str(), field.shared.as_str()] {
                // several fields share a name, which is offered once
                if name.is_empty() || offered.iter().any(|known| known.name == name) {
                    continue;
                }
                if let Some(named) = PacketNames.find(name) {
                    offered.push(Offered {
                        name: name.to_owned(),
                        about: field.label.as_str().to_owned(),
                        named,
                    });
                }
            }
        }
        Self { of: Of::Packets, offered }
    }

    /// What CAN frames offer, their signals by `database`.
    #[must_use]
    pub fn can(database: Option<Arc<Database>>) -> Self {
        let frame = [
            ("id", "The identifier, such as 0x123", Kind::Natural),
            ("extended", "Whether the identifier has 29 bits", Kind::Flag),
            ("length", "The bytes of data", Kind::Natural),
            ("data", "The bytes, such as data == \"01:02\" or data[0] == 1", Kind::Bytes),
            ("kind", "data, remote or FD", Kind::Text),
        ];
        let mut offered: Vec<Offered> = frame.into_iter().map(|(name, about, kind)| field(name, about, kind)).collect();
        if let Some(database) = &database {
            offered.push(field("name", "The name of the message, by the DBC file", Kind::Text));
            offered.extend(signal_names(database));
        }
        Self { of: Of::Can(database), offered }
    }

    /// What a filter track is made by: `offered`, the fields of the events that read as numbers, under the names the analysis
    /// takes. [Self::as_track] gives the range of one of them.
    #[must_use]
    pub const fn numbers(offered: Vec<Offered>) -> Self {
        Self { of: Of::Numbers, offered }
    }

    fn columns(columns: ItemColumns) -> Self {
        // the last column of a described type is a text of what it does not declare
        let is_field = |name: &str| name != sw_reader::FIELDS_COLUMN && name != sw_reader::OTHER_FIELDS_COLUMN;
        let fields = columns.columns().iter().filter(|column| is_field(&column.name));
        let offered = fields.map(|column| {
            let about = match (column.about.is_empty(), column.unit.is_empty()) {
                (_, true) => column.about.clone(),
                (true, false) => format!("in {}", column.unit),
                (false, false) => format!("{}, in {}", column.about, column.unit),
            };
            field(&column.name, &about, kind_of(column.kind))
        });
        Self { offered: offered.collect(), of: Of::Columns(columns) }
    }

    /// The names a filter may use, in the order to offer them.
    #[must_use]
    pub fn offered(&self) -> &[Offered] {
        &self.offered
    }

    /// Whether the items are captured packets, whose filters also have the language of the packets panel.
    #[must_use]
    pub const fn is_packets(&self) -> bool {
        matches!(self.of, Of::Packets)
    }

    /// Texts that show the language, on fields that are there.
    #[must_use]
    pub fn examples(&self) -> Vec<String> {
        match &self.of {
            Of::Packets => ["tcp.port == 443", "arp or icmp", "ip.addr == 192.0.2.0/24"].map(str::to_owned).into(),
            Of::Can(database) => {
                let mut texts = vec!["id == 0x123".to_owned(), "id in 0x100..=0x1FF && length == 8".to_owned()];
                let signal = database.as_ref().and_then(|database| signal_names(database).next());
                texts.extend(signal.map(|signal| format!("{} > 0", signal.name)));
                texts
            }
            Of::Columns(_) | Of::Told => self.offered.iter().filter_map(example).take(EXAMPLES_MAX).collect(),
            Of::Numbers => self.offered.iter().take(EXAMPLES_MAX).map(range_example).collect(),
        }
    }

    /// Reads `text`, for a person or an agent that writes it.
    ///
    /// # Errors
    ///
    /// Where it is wrong and why.
    pub fn check(&self, text: &str, language: Option<&dyn Language>) -> Result<(), FilterError> {
        self.rule(text, language, &Known { fields: self, takes_others: false }).map(drop)
    }

    /// Reads `text` as [Self::check] does, for a track of what it matches: one that no analysis takes is wrong too.
    ///
    /// # Errors
    ///
    /// Where it is wrong and why.
    pub fn check_track(&self, text: &str, language: Option<&dyn Language>) -> Result<(), FilterError> {
        self.check(text, language)?;
        let kept = self.as_track(text, language);
        kept.map(drop).map_err(|why| FilterError::wrong(Bytes::new(0), why))
    }

    /// What analysis makes a track of the items that `text` matches.
    ///
    /// # Errors
    ///
    /// Why none does, for a person.
    pub fn as_track(&self, text: &str, language: Option<&dyn Language>) -> Result<Keep, &'static str> {
        match self.kept(text, language).map_err(|_| "The filter reads no more: change it first")? {
            // a packet lane keeps its filter as a text of the packets panel
            Rule::Packets(_) if sw_net::Filter::parse(text).is_ok() => Ok(Keep::Packets(text.to_owned())),
            Rule::Packets(_) => Err("A track of packets takes a filter as the Packets panel writes it, such as udp.port == 53"),
            Rule::Items(filter) => {
                let range = filter.range().filter(|range| has_same_paths(self, range.name));
                let range = range.ok_or("A track of matches takes one field with a lower or an upper bound, such as length > 4")?;
                Ok(Keep::Range {
                    field: range.name.to_owned(),
                    above: range.above,
                    below: range.below,
                })
            }
        }
    }

    /// Reads `text` as it was kept: a name that the first items of the track do not have yet may come later.
    pub(crate) fn kept(&self, text: &str, language: Option<&dyn Language>) -> Result<Rule, FilterError> {
        let takes_others = matches!(self.of, Of::Told);
        self.rule(text, language, &Known { fields: self, takes_others })
    }

    fn rule(&self, text: &str, language: Option<&dyn Language>, names: &Known<'_>) -> Result<Rule, FilterError> {
        let expression = |names: &dyn Names| match language {
            Some(language) => language.filter(text, names),
            None => Err(FilterError::NotYet { at: Bytes::new(0), what: "expressions" }),
        };
        if !self.is_packets() {
            return expression(names).map(Rule::Items);
        }
        // the language of the packets panel first: people paste such filters
        let wrong = match sw_net::Filter::parse(text) {
            Ok(filter) => return Ok(Rule::Packets(filter)),
            Err(wrong) => wrong,
        };
        match expression(&PacketNames) {
            Ok(filter) => Ok(Rule::Packets(filter.into())),
            // the one that understood more of the text says what is wrong with it
            Err(other) if other.at() > wrong.at() => Err(other),
            Err(_) => Err(wrong),
        }
    }
}

/// Most examples made of the fields of a track.
const EXAMPLES_MAX: usize = 3;

/// The names of the fields of a track.
struct Known<'f> {
    fields: &'f Fields,
    /// Any other name is one too, of a value not known before it is read.
    takes_others: bool,
}

impl Names for Known<'_> {
    fn find(&self, name: &str) -> Option<Named> {
        let known = self.fields.offered.iter().find(|offered| offered.name == name);
        known.map(|offered| offered.named).or(self.takes_others.then_some(Named::Field(Kind::Any)))
    }
}

fn field(name: &str, about: &str, kind: Kind) -> Offered {
    Offered {
        name: name.to_owned(),
        about: about.to_owned(),
        named: Named::Field(kind),
    }
}

const fn kind_of(kind: ColumnKind) -> Kind {
    match kind {
        ColumnKind::Bool => Kind::Flag,
        ColumnKind::Int { min: 0.., .. } => Kind::Natural,
        ColumnKind::Int { .. } => Kind::Whole,
        ColumnKind::F32 | ColumnKind::F64 => Kind::Real,
        ColumnKind::Text => Kind::Text,
        ColumnKind::Bytes => Kind::Bytes,
    }
}

/// A test of `offered`, for a kind that has a simple one.
fn example(offered: &Offered) -> Option<String> {
    let Named::Field(kind) = offered.named else { return None };
    let name = &offered.name;
    match kind {
        Kind::Natural | Kind::Whole | Kind::Real => Some(format!("{name} > 0")),
        Kind::Flag => Some(name.clone()),
        Kind::Text => Some(format!("{name} == \"text\"")),
        _ => None,
    }
}

/// A range of `offered` as a filter track takes it: a flag alone is no range.
fn range_example(offered: &Offered) -> String {
    let asks = match offered.named {
        Named::Field(Kind::Flag) => "== true",
        _ => "> 0",
    };
    format!("{} {asks}", offered.name)
}

/// The signals of `database` as names: each alone, and those that several messages have with their message.
fn signal_names(database: &Database) -> impl Iterator<Item = Offered> + '_ {
    let mut times: BTreeMap<&str, usize> = BTreeMap::new();
    for signal in database.messages.values().flat_map(|message| &message.signals) {
        *times.entry(&signal.name).or_default() += 1;
    }
    let mut told: BTreeSet<&str> = BTreeSet::new();
    let all = database
        .messages
        .values()
        .flat_map(|message| message.signals.iter().map(move |signal| (message, signal)));
    all.flat_map(move |(message, signal)| {
        let is_shared = times.get(signal.name.as_str()).is_some_and(|times| *times > 1);
        let whole = Offered {
            name: lane_name(message, signal),
            ..signal_field(message, signal)
        };
        // a shared name is offered once, and means any of them
        let first = told.insert(&signal.name);
        [first.then(|| signal_field(message, signal)), is_shared.then_some(whole)].into_iter().flatten()
    })
}

fn signal_field(message: &Message, signal: &Signal) -> Offered {
    let about = match (signal.unit.is_empty(), signal.labels.is_empty()) {
        (false, _) => format!("Signal of {}, in {}", message.name, signal.unit),
        (true, false) => format!("Signal of {}, a number or its name", message.name),
        (true, true) => format!("Signal of {}", message.name),
    };
    // a number, or the name the file gives it
    field(&signal.name, &about, if signal.labels.is_empty() { Kind::Real } else { Kind::Any })
}

/// The names the first items of `opened` have.
fn told_names(opened: &Opened<'_>) -> Result<Vec<Offered>, StoreError> {
    let numbers = opened.reader.numbers().unwrap_or_default();
    let mut names: Vec<Offered> = Vec::new();
    for item in opened
        .reader
        .numbered(numbers.first..numbers.end.min(numbers.first.saturating_add(NAMED_ITEMS_MAX.get())))
    {
        let item = item?;
        for (name, _) in opened.decoder.decode_numbered(&item).told_cells() {
            if names.len() < NAMES_MAX && names.iter().all(|known| known.name != name) {
                names.push(field(name, "", Kind::Any));
            }
        }
    }
    Ok(names)
}

/// Whether items of this decoder are told by the parts of a type of an API, so that others read a field by the same path.
pub(crate) fn has_same_paths(fields: &Fields, name: &str) -> bool {
    match &fields.of {
        // a quantity is written here in the unit with its prefix, elsewhere in the one without
        Of::Columns(columns) => columns.is_typed() && columns.columns().iter().any(|column| column.name == name && column.unit.is_empty()),
        Of::Numbers => fields.offered.iter().any(|offered| offered.name == name),
        Of::Packets | Of::Can(_) | Of::Told => false,
    }
}
