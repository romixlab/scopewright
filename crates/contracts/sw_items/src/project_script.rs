//! A script of a project (SCR-1): the value at the path `scripts/<name>`, so a saved project holds the text of its programs,
//! its analyses (SCR-4) and its decoders (DEC-6).
//!
//! The payload is a [StoredScript] in shrink_wrap bytes; the script's name is its path, and a move of the path renames it.
//! It never says whose rights a script has nor that a person agreed to it: the app keeps that on its PC, as a project may
//! come from anyone.
//!
//! A project of an older version keeps each script as a user item about the whole project, a [ProjectScript]. Such an item
//! is read and never written: its script runs once it is put at a path. One item stays in use, that with the number 0: it
//! keeps the greatest number given.

use ww_api::prelude::*;

/// The path of the value's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const STORED_SCRIPT_PATH: &str = "project_script::StoredScript";

/// The path of the type of an older version's item in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const PROJECT_SCRIPT_PATH: &str = "project_script::ProjectScript";

/// Longest name of a script, in bytes.
pub const SCRIPT_NAME_MAX: usize = 64;
/// Longest text of a script, in bytes.
pub const SCRIPT_TEXT_MAX: usize = 49_152;

/// One script, as the project stores it at its path.
// spirit-level: allow(dead-pub) the wire type that defines the value; std code takes its generated StoredScriptOwned
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StoredScript<'i> {
    /// Its number in the project, which its analyses and decoders name. A rename keeps it.
    pub id: u32,
    /// What it is for.
    pub used_as: ScriptPurpose,
    /// The revision of its text.
    pub revision: u32,
    /// Its text.
    pub text: MaxLen<&'i str, SCRIPT_TEXT_MAX>,
}

/// The script that the item `value` of type `path` of `krate` holds; none for an item of another type, one that does not read,
/// and one with a purpose a later version added.
#[cfg(feature = "std")]
pub fn read(krate: &str, path: &str, value: &[u8]) -> Option<StoredScriptOwned> {
    use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;
    if krate != crate::ITEMS_CRATE || path != STORED_SCRIPT_PATH {
        return None;
    }
    let script = StoredScriptOwned::from_ww_bytes_owned(value).ok()?;
    (!matches!(script.used_as, ScriptPurpose::Unknown(_))).then_some(script)
}

/// One script, as an older version stored it in a user item.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ProjectScript<'i> {
    /// Its number in the project, which its analyses and decoders name.
    pub id: u32,
    /// The greatest number the project had given when this item was put: a new script gets a greater one than any
    /// item says, so no other script takes the number of a removed one.
    pub given: u32,
    /// Its name.
    pub name: MaxLen<&'i str, SCRIPT_NAME_MAX>,
    /// What it is for.
    pub used_as: ScriptPurpose,
    /// The revision of its text.
    pub revision: u32,
    /// Its text.
    pub text: MaxLen<&'i str, SCRIPT_TEXT_MAX>,
}

/// What a stored script is for.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum ScriptPurpose {
    /// A program that calls commands, run by hand.
    Program,
    /// An analysis: it reads a track and writes others.
    Analysis,
    /// A decoder: it reads items and writes others.
    Decoder,
    /// A look: it says how the items of a track are shown (SCR-12).
    #[since = "w1.19"]
    Look,
}
