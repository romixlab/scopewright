//! A made item type with every shape a program of its own may send, and items of it.
//!
//! The type is `Status` of the crate `own_types`, which exists only as the bundle [api] makes: what splits a track of
//! it into lanes knows it from its description, as it knows a type of a device or a program.

mod shapes;

use shapes::{array, choice, def, field, named, num, structure, unnamed, variant};
use std::sync::OnceLock;
use sw_items::ItemCrate;
use ww_numeric::{NumericBaseType, NumericValue};
use ww_self::hash::{SIGNATURE_LEN, api_hash};
use ww_self::{ApiBundleOwned, FieldsOwned, FieldsValueOwned, TypeOwned, ValueOwned};
use ww_version::{FullVersion, Version};

/// The name of the made crate.
pub const CRATE: &str = "own_types";
/// The path of the made type in [CRATE].
pub const PATH: &str = "Status";
/// How many places the long array has.
const LONG: u32 = 32;
/// How many places the short array has.
const SHORT: u32 = 3;

/// Where each definition is in [api].
mod at {
    use shrink_wrap::UNib32;

    pub(crate) const MODE: UNib32 = UNib32(0);
    pub(crate) const DRIVE: UNib32 = UNib32(1);
    pub(crate) const TROUBLE: UNib32 = UNib32(2);
    pub(crate) const INNER: UNib32 = UNib32(3);
    pub(crate) const OUTER: UNib32 = UNib32(4);
    pub(crate) const STATUS: UNib32 = UNib32(5);
}

/// What the plain enum says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// It waits.
    Idle,
    /// It works.
    Run,
}

/// What the enum with fields holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Drive {
    /// Nothing.
    Off,
    /// A number and a text by name.
    Speed {
        /// Turns per minute.
        rpm: u16,
        /// Why it turns.
        note: String,
    },
    /// One number without a name.
    Hold(u16),
}

/// One item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// A bool.
    pub on: bool,
    /// A plain enum.
    pub mode: Mode,
    /// An enum with fields.
    pub drive: Drive,
    /// An option.
    pub limit: Option<u16>,
    /// A result: a number, or the error `Hot`.
    pub last: Result<u16, ()>,
    /// The short array.
    pub cells: [u16; SHORT as usize],
    /// The number two structs down, and the bool beside it.
    pub deep: (u16, bool),
}

impl Default for Status {
    fn default() -> Self {
        Self {
            on: false,
            mode: Mode::Idle,
            drive: Drive::Off,
            limit: None,
            last: Ok(0),
            cells: [0; SHORT as usize],
            deep: (0, false),
        }
    }
}

impl Status {
    /// The item as a value of [status_type].
    pub fn value(&self) -> ValueOwned {
        let mode = match self.mode {
            Mode::Idle => unit("Idle"),
            Mode::Run => unit("Run"),
        };
        let drive = match &self.drive {
            Drive::Off => unit("Off"),
            Drive::Speed { rpm, note } => {
                let fields = vec![
                    ("rpm".to_owned(), number(*rpm)),
                    ("note".to_owned(), ValueOwned::String(note.clone())),
                ];
                ValueOwned::Enum {
                    variant: "Speed".to_owned(),
                    fields: FieldsValueOwned::Named(fields),
                }
            }
            Drive::Hold(at) => ValueOwned::Enum {
                variant: "Hold".to_owned(),
                fields: FieldsValueOwned::Unnamed(vec![number(*at)]),
            },
        };
        let last = match self.last {
            Ok(value) => Ok(Box::new(number(value))),
            Err(()) => Err(Box::new(unit("Hot"))),
        };
        let inner = record(vec![("level", number(self.deep.0)), ("closed", ValueOwned::Bool(self.deep.1))]);
        record(vec![
            ("on", ValueOwned::Bool(self.on)),
            ("mode", mode),
            ("drive", drive),
            ("limit", ValueOwned::Option(self.limit.map(|limit| Box::new(number(limit))))),
            ("last", ValueOwned::Result(last)),
            ("cells", ValueOwned::Array(self.cells.iter().copied().map(number).collect())),
            ("map", ValueOwned::Array((0..LONG).map(|_| number(0)).collect())),
            ("list", ValueOwned::Vec(vec![number(1), number(2)])),
            ("outer", record(vec![("inner", inner)])),
        ])
    }

    /// The item as a program sends it.
    ///
    /// # Panics
    ///
    /// When the made type and the value differ, a mistake of this crate.
    pub fn bytes(&self) -> Vec<u8> {
        self.value().ser_shrink_wrap_dyn(&status_type(), api()).expect("the value is of the made type")
    }
}

/// The bundle that defines the made type.
///
/// # Panics
///
/// When the bundle does not hold together, a mistake of this crate.
pub fn api() -> &'static ApiBundleOwned {
    static API: OnceLock<ApiBundleOwned> = OnceLock::new();
    API.get_or_init(|| {
        let mut api = shapes::bundle(CRATE, definitions());
        ww_self::generics::prepare(&mut api).expect("the made bundle holds together");
        api
    })
}

/// The made type, in [api].
pub fn status_type() -> TypeOwned {
    def(at::STATUS)
}

/// The plain enum that [Mode] is, in [api].
pub fn mode_type() -> TypeOwned {
    def(at::MODE)
}

/// The made crate as a track and a run name it.
///
/// # Panics
///
/// When the bundle does not encode, a mistake of this crate.
pub fn item_crate() -> &'static ItemCrate {
    static ITEMS: OnceLock<ItemCrate> = OnceLock::new();
    static BUNDLE: OnceLock<(Vec<u8>, [u8; SIGNATURE_LEN])> = OnceLock::new();
    ITEMS.get_or_init(|| {
        let (bundle, hash) = BUNDLE.get_or_init(|| {
            let bytes = ww_self::snapshot::encode(api()).expect("the made bundle encodes");
            let hash = api_hash(&bytes);
            (bytes, hash)
        });
        ItemCrate {
            version: FullVersion::new(CRATE, Version::new(1, 0, 0)),
            wire: sw_items::WIRE,
            hash,
            bundle,
        }
    })
}

/// The definitions, in the order of [at].
fn definitions() -> Vec<TypeOwned> {
    let u16_ty = || num(NumericBaseType::U16);
    let none = || FieldsOwned::Unit;
    let speed = named(vec![field("rpm", u16_ty()), field("note", TypeOwned::String)]);
    vec![
        choice("Mode", vec![variant("Idle", 0, none()), variant("Run", 1, none())]),
        choice(
            "Drive",
            vec![
                variant("Off", 0, none()),
                variant("Speed", 1, speed),
                variant("Hold", 2, unnamed(u16_ty())),
            ],
        ),
        choice("Trouble", vec![variant("Hot", 0, none()), variant("Cold", 1, none())]),
        structure("Inner", vec![field("level", u16_ty()), field("closed", TypeOwned::Bool)]),
        structure("Outer", vec![field("inner", def(at::INNER))]),
        structure(
            PATH,
            vec![
                field("on", TypeOwned::Bool),
                field("mode", def(at::MODE)),
                field("drive", def(at::DRIVE)),
                field("limit", TypeOwned::Option { some_ty: Box::new(u16_ty()) }),
                field("last", TypeOwned::Result { ok_ty: Box::new(u16_ty()), err_ty: Box::new(def(at::TROUBLE)) }),
                field("cells", array(SHORT, u16_ty())),
                field("map", array(LONG, u16_ty())),
                field("list", TypeOwned::Vec(Box::new(u16_ty()))),
                field("outer", def(at::OUTER)),
            ],
        ),
    ]
}

fn number(value: u16) -> ValueOwned {
    ValueOwned::Numeric(NumericValue::U16(value))
}

fn unit(variant: &str) -> ValueOwned {
    ValueOwned::Enum { variant: variant.to_owned(), fields: FieldsValueOwned::Unit }
}

fn record(fields: Vec<(&str, ValueOwned)>) -> ValueOwned {
    let fields = fields.into_iter().map(|(name, value)| (name.to_owned(), value)).collect();
    ValueOwned::Struct { fields: FieldsValueOwned::Named(fields) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_reads_back_as_it_was_written() {
        let drive = Drive::Speed { rpm: 900, note: "warm".to_owned() };
        let item = Status {
            on: true,
            mode: Mode::Run,
            drive,
            limit: Some(5),
            last: Err(()),
            cells: [1, 2, 3],
            deep: (7, true),
        };
        let read = ValueOwned::des_shrink_wrap_dyn(&item.bytes(), &status_type(), api()).expect("it decodes");
        assert_eq!(read, item.value());
    }
}
