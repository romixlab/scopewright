//! What a firmware file says of its log: the format strings, by the index a frame names them with.
//!
//! defmt keeps them as symbols of the sections `.defmt` and `.defmt.*`: the name of a symbol is JSON with a tag and the
//! text, its address is the index. They are read as defmt-decoder 1.2.0 reads them (`src/elf2table/mod.rs`).

use crate::decode::Unread;
use crate::layout::Layout;
use crate::lines::Level;
use object::{File, Object as _, ObjectSection as _, ObjectSymbol as _, SectionIndex};
use std::collections::BTreeMap;
use std::fmt;
use ww_si::Index;
use ww_si::units::Item;

/// The versions of defmt's wire format this app reads.
const VERSIONS: [&str; 2] = ["3", "4"];

/// The index of a format string: a frame names it in two bytes.
pub type FormatIndex = Index<Item, u16>;

/// How the frames of a log are encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// Not at all: one frame after the other.
    Raw,
    /// As rzCOBS, a zero after each.
    Rzcobs,
}

/// Why a file has no table.
#[derive(Debug)]
pub enum TableError {
    /// It is no ELF file, or a broken one.
    Elf(object::Error),
    /// It holds nothing of defmt.
    NoLog,
    /// It holds format strings but does not say which defmt wrote them, or says so twice.
    NoVersion,
    /// It is of a wire format this app does not read.
    Version(String),
    /// It does not say how its frames are encoded, or says something else than raw or rzcobs.
    Encoding,
    /// This symbol of defmt is not as defmt writes it.
    Symbol(String),
    /// It gives two formats for the time of a frame.
    TwoTimes,
}

impl fmt::Display for TableError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Elf(error) => write!(f, "{error}"),
            Self::NoLog => f.write_str("it has no defmt log"),
            Self::NoVersion => f.write_str("it does not name one version of defmt's wire format"),
            Self::Version(version) => {
                write!(f, "its defmt wire format is {version}, the app reads {}", VERSIONS.join(" and "))
            }
            Self::Encoding => f.write_str("it does not name one encoding of its frames that the app knows"),
            Self::Symbol(name) => write!(f, "this symbol is not as defmt writes it: {name}"),
            Self::TwoTimes => f.write_str("it gives two formats for the time of a frame"),
        }
    }
}

impl std::error::Error for TableError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Elf(error) => Some(error),
            _ => None,
        }
    }
}

impl From<object::Error> for TableError {
    fn from(error: object::Error) -> Self {
        Self::Elf(error)
    }
}

/// What an index stands for. Its [`Layout`] is an error when the app does not know the format string.
#[derive(Debug)]
pub enum Entry {
    /// A message, with its level when it has one: what a frame starts with.
    Message(Option<Level>, Result<Layout, Unread>),
    /// How a type is shown inside a message. An enum has one for each of its variants.
    Part(Vec<Result<Layout, Unread>>),
    /// An interned string.
    Text(String),
}

/// The flags of one `defmt::bitflags!`, as the format string and the symbols of its values name it.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FlagsName {
    /// The type.
    pub name: String,
    /// The package it is in.
    pub package: String,
    /// What tells two of one name apart.
    pub disambiguator: String,
    /// The crate it is in.
    pub crate_name: Option<String>,
}

/// One flag: its name and its value.
pub type Flag = (String, u128);

/// The table of a firmware file.
#[derive(Debug)]
pub struct Table {
    encoding: Encoding,
    entries: BTreeMap<FormatIndex, Entry>,
    time: Option<Result<Layout, Unread>>,
    flags: BTreeMap<FlagsName, BTreeMap<u32, Flag>>,
}

impl Table {
    /// The table in `file`.
    ///
    /// # Errors
    ///
    /// When it has none, or one this app cannot read.
    pub fn of(file: &File<'_>) -> Result<Self, TableError> {
        let is_defmt = |name: &str| name == ".defmt" || name.starts_with(".defmt.");
        let sections = file.sections().filter(|section| section.name().is_ok_and(is_defmt));
        let sections: Vec<SectionIndex> = sections.map(|section| section.index()).collect();
        let versions = named(file, "_defmt_version_ = ");
        if sections.is_empty() && versions.is_empty() {
            return Err(TableError::NoLog);
        }
        check(&versions)?;
        let mut table = Self {
            encoding: encoding(file)?,
            entries: BTreeMap::new(),
            time: None,
            flags: BTreeMap::new(),
        };
        for symbol in file.symbols() {
            if symbol.section_index().is_some_and(|section| sections.contains(&section)) {
                table.add(file, &symbol)?;
            }
        }
        Ok(table)
    }

    /// How the frames are encoded.
    pub fn encoding(&self) -> Encoding {
        self.encoding
    }

    /// What `index` stands for.
    pub fn entry(&self, index: FormatIndex) -> Option<&Entry> {
        self.entries.get(&index)
    }

    /// The format of the time each frame starts with, if it does.
    pub fn time(&self) -> Option<&Result<Layout, Unread>> {
        self.time.as_ref()
    }

    /// The flags of `name`, in the order they are declared.
    pub fn flags(&self, name: &FlagsName) -> Option<impl Iterator<Item = &Flag>> {
        self.flags.get(name).map(BTreeMap::values)
    }

    fn add(&mut self, file: &File<'_>, symbol: &object::Symbol<'_, '_>) -> Result<(), TableError> {
        let Some(name) = symbol.name().ok().filter(|name| !is_marker(name)) else {
            return Ok(());
        };
        let broken = || TableError::Symbol(name.to_owned());
        let said = Said::of(name).ok_or_else(broken)?;
        match said.tag.as_str() {
            "defmt_timestamp" => {
                let first = self.time.replace(Layout::of(&said.data));
                return if first.is_some() { Err(TableError::TwoTimes) } else { Ok(()) };
            }
            "defmt_bitflags_value" => {
                let value = flag_value(file, symbol)?.ok_or_else(broken)?;
                let (name, place, flag) = said.flag().ok_or_else(broken)?;
                self.flags.entry(name).or_default().insert(place, (flag, value));
            }
            _ => {
                if let (Some(entry), Ok(address)) = (said.entry(), u16::try_from(symbol.address())) {
                    self.entries.insert(FormatIndex::new(address), entry);
                }
            }
        }
        Ok(())
    }
}

/// Whether the app reads a file that names these `versions` of defmt's format.
fn check(versions: &[&str]) -> Result<(), TableError> {
    match versions {
        [version] if VERSIONS.contains(version) => Ok(()),
        [version] => Err(TableError::Version((*version).to_owned())),
        _ => Err(TableError::NoVersion),
    }
}

fn encoding(file: &File<'_>) -> Result<Encoding, TableError> {
    match named(file, "_defmt_encoding_ = ").as_slice() {
        ["raw"] => Ok(Encoding::Raw),
        ["rzcobs"] => Ok(Encoding::Rzcobs),
        _ => Err(TableError::Encoding),
    }
}

/// What the symbols of `file` that start with `key` say after it. LLD keeps the quotes of a linker script.
fn named<'f>(file: &File<'f>, key: &str) -> Vec<&'f str> {
    let names = file.symbols().filter_map(|symbol| symbol.name().ok());
    names.filter_map(|name| name.trim_matches('"').strip_prefix(key)).collect()
}

/// Whether the symbol `name` of a defmt section is one of the linker or the build, no format string.
fn is_marker(name: &str) -> bool {
    let is_mapping = name == "$d" || name.starts_with("$d.");
    let is_defmts = name.starts_with("_defmt") || name.starts_with("\"_defmt") || name.starts_with("__DEFMT_MARKER");
    name.is_empty() || is_mapping || is_defmts
}

/// The value of the flag at `symbol`, which takes 16 bytes.
fn flag_value(file: &File<'_>, symbol: &object::Symbol<'_, '_>) -> Result<Option<u128>, TableError> {
    let Some(section) = symbol.section_index().filter(|_| symbol.size() == 16) else {
        return Ok(None);
    };
    let bytes = file.section_by_index(section)?.data_range(symbol.address(), symbol.size())?;
    Ok(bytes.and_then(|bytes| bytes.try_into().ok()).map(u128::from_le_bytes))
}

/// What the name of a symbol says.
struct Said {
    tag: String,
    data: String,
    package: String,
    disambiguator: String,
    crate_name: Option<String>,
}

impl Said {
    fn of(name: &str) -> Option<Self> {
        let symbol: serde_json::Value = serde_json::from_str(name).ok()?;
        let part = |key: &str| symbol.get(key)?.as_str().map(str::to_owned);
        Some(Self {
            tag: part("tag")?,
            data: part("data")?,
            package: part("package")?,
            disambiguator: part("disambiguator")?,
            crate_name: part("crate_name"),
        })
    }

    /// What the index of the symbol stands for, when it is one a frame can hold.
    fn entry(self) -> Option<Entry> {
        let entry = match self.tag.as_str() {
            "defmt_println" => Entry::Message(None, Layout::of(&self.data)),
            // text a type writes itself: a `|` in it is no list of variants
            "defmt_write" => Entry::Part(vec![Layout::of(&self.data)]),
            "defmt_prim" | "defmt_derived" | "defmt_bitflags" => Entry::Part(self.data.split('|').map(Layout::of).collect()),
            "defmt_str" => Entry::Text(self.data),
            tag => {
                let level = tag.strip_prefix("defmt_").and_then(Level::named)?;
                Entry::Message(Some(level), Layout::of(&self.data))
            }
        };
        Some(entry)
    }

    /// The type, the place among its flags and the name of the flag this is: `Name::0::FLAG`.
    fn flag(self) -> Option<(FlagsName, u32, String)> {
        let mut parts = self.data.split("::");
        let (Some(name), Some(place), Some(flag), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
            return None;
        };
        let (place, flag) = (place.parse().ok()?, flag.to_owned());
        let name = FlagsName {
            name: name.to_owned(),
            package: self.package,
            disambiguator: self.disambiguator,
            crate_name: self.crate_name,
        };
        Some((name, place, flag))
    }
}
