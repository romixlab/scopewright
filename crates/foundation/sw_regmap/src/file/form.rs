//! The map file as it is written. What stands at a place an error can be about is kept with that place.

use super::error::{Refused, Why};
use super::notation::beginning;
use super::{FORMAT, FORMAT_VERSION};
use crate::{Access, AddressStep, ByteOrder};
use alloc::string::String;
use alloc::vec::Vec;
use serde::{Deserialize, Serialize};
use toml::Spanned;

/// The format and its version, whatever else the file holds.
#[derive(Deserialize)]
pub(super) struct Head {
    format: Spanned<String>,
    version: Spanned<u32>,
}

impl Head {
    /// Refuses another format, and a version this app does not read.
    pub(super) fn check(&self) -> Result<(), Refused> {
        let (format, version) = (self.format.get_ref(), *self.version.get_ref());
        let why = || Why::Format { format: beginning(format), version };
        if format != FORMAT {
            return Err(Refused::new(&self.format, why()));
        }
        if version != FORMAT_VERSION {
            return Err(Refused::new(&self.version, why()));
        }
        Ok(())
    }
}

/// A map file.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Form {
    pub(super) format: String,
    pub(super) version: u32,
    pub(super) id: Spanned<String>,
    pub(super) chip: Spanned<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) description: Option<Spanned<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) address: Option<Spanned<String>>,
    #[serde(rename = "register_address_bytes", default, skip_serializing_if = "Option::is_none")]
    pub(super) register_address: Option<Spanned<usize>>,
    #[serde(with = "StepWord", default, skip_serializing_if = "is_byte")]
    pub(super) step: AddressStep,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) order: Option<Order>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) check: Option<Spanned<CheckForm>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) group: Vec<Spanned<GroupForm>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) register: Vec<Spanned<RegisterForm>>,
}

/// How the chip is told from another.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CheckForm {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) ask: Option<Spanned<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) from: Option<Spanned<String>>,
    pub(super) expect: Spanned<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) mask: Option<Spanned<String>>,
}

/// A group of registers.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GroupForm {
    pub(super) name: Spanned<String>,
    pub(super) addresses: Spanned<Vec<Spanned<String>>>,
}

/// A register.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RegisterForm {
    pub(super) address: Spanned<String>,
    pub(super) name: Spanned<String>,
    #[serde(rename = "bytes")]
    pub(super) width: Spanned<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) order: Option<Order>,
    #[serde(with = "AccessWord", default = "only_read", skip_serializing_if = "is_only_read")]
    pub(super) access: Access,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) description: Option<Spanned<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) signed: Option<Spanned<bool>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) times: Option<Spanned<i32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) divide: Option<Spanned<u32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) plus: Option<Spanned<i32>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) decimals: Option<Spanned<u8>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) unit: Option<Spanned<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) field: Vec<Spanned<FieldForm>>,
}

/// A field of a register.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FieldForm {
    pub(super) bits: Spanned<String>,
    pub(super) name: Spanned<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) description: Option<Spanned<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) values: Option<Spanned<Vec<Spanned<String>>>>,
}

/// The words for [AddressStep].
#[derive(Serialize, Deserialize)]
#[serde(remote = "AddressStep", rename_all = "kebab-case")]
enum StepWord {
    Byte,
    Register,
}

/// The words for [Access].
#[derive(Serialize, Deserialize)]
#[serde(remote = "Access", rename_all = "kebab-case")]
enum AccessWord {
    Read,
    ReadWrite,
    ClearBits,
}

/// The words for [ByteOrder].
#[derive(Serialize, Deserialize)]
#[serde(remote = "ByteOrder", rename_all = "kebab-case")]
enum OrderWord {
    LowFirst,
    HighFirst,
}

/// A byte order that may be left out.
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Order(#[serde(with = "OrderWord")] pub(super) ByteOrder);

fn is_byte(step: &AddressStep) -> bool {
    *step == AddressStep::Byte
}

/// What a host may do with a register the file does not tell it of.
const fn only_read() -> Access {
    Access::Read
}

fn is_only_read(access: &Access) -> bool {
    *access == Access::Read
}
