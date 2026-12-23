//! A script of a project (SCR-1): a user item of the project, so a saved project holds the text of its programs, its
//! analyses (SCR-4) and its decoders (DEC-6).
//!
//! The item is about the whole project, without anchors; one item per script, put again at a save when it changed, and
//! deleted when the script is removed. The payload is a [ProjectScript] in shrink_wrap bytes. It never says whose
//! rights a script has nor that a person agreed to it: the app keeps that on its PC, as a project may come from
//! anyone.

use ww_api::prelude::*;

/// The path of the item's type in [ITEMS_CRATE](crate::ITEMS_CRATE).
pub const PROJECT_SCRIPT_PATH: &str = "project_script::ProjectScript";

/// Longest name of a script, in bytes.
pub const SCRIPT_NAME_MAX: usize = 64;
/// Longest text of a script, in bytes.
pub const SCRIPT_TEXT_MAX: usize = 49_152;

/// One script, as the project stores it.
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
}
