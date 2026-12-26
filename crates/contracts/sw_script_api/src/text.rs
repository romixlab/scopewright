//! A script and its text.

use sw_api_types::ActorId;
use ww_api::prelude::*;

/// Most scripts in a project.
pub const SCRIPTS_MAX: usize = 128;
/// Longest name of a script, in bytes.
pub const SCRIPT_NAME_MAX: usize = 64;
/// Longest text of a script, in bytes: it fits a reply with its info.
pub const SCRIPT_TEXT_MAX: usize = 49_152;
/// Most places one edit changes.
pub const EDIT_PARTS_MAX: usize = 32;

/// A script of a project; the project gives the number, and never again to another.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord))]
pub struct ScriptId(pub u32);

/// A state of a script's text: each edit makes the next.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord))]
pub struct ScriptRevision(pub u32);

/// What a script is for.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash), ww_repr = u4)]
pub enum ScriptUse {
    /// A program that calls commands, run by hand.
    Program,
    /// An analysis: `analyse(input, settings)` reads a track and writes others. It has no commands.
    Analysis,
    /// A decoder: `start`, `feed`, `gap` and `finish` read items and write others. It has no commands.
    Decoder,
    /// A look: `show(item)` says how an item of a track is shown, `summary(items, count)` what a group of them says. It has no
    /// commands and keeps nothing between two calls. `session.looks.choose` gives it a track.
    Look,
}

/// A script as a list shows it.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ScriptInfo<'i> {
    /// Its id.
    pub script: ScriptId,
    /// Its name.
    pub name: MaxLen<&'i str, SCRIPT_NAME_MAX>,
    /// What it is for.
    pub used_as: ScriptUse,
    /// Its text's revision.
    pub revision: ScriptRevision,
    /// Who made that revision; `None` when it came with the project.
    pub changed_by: Option<ActorId>,
    /// Whether it waits for a first Run: it came with a project and no one here wrote or ran it.
    pub waits: bool,
    /// Whether it is still in the way of an older version: it is read, and it does not run nor change before
    /// `data.bring_in_old`. Its name is the one it gets then.
    pub is_old: bool,
}

/// A script with its text.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ScriptText<'i> {
    /// The script.
    pub info: ScriptInfo<'i>,
    /// Its text at [ScriptInfo::revision].
    pub text: MaxLen<&'i str, SCRIPT_TEXT_MAX>,
}

/// A script to add.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct NewScript<'i> {
    /// Its name, which no other script of the project has.
    pub name: MaxLen<&'i str, SCRIPT_NAME_MAX>,
    /// What it is for.
    pub used_as: ScriptUse,
    /// Its text.
    pub text: MaxLen<&'i str, SCRIPT_TEXT_MAX>,
}

/// A change of a script's text.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum TextChange<'i> {
    /// This is the text now.
    Whole(MaxLen<&'i str, SCRIPT_TEXT_MAX>),
    /// Each part replaces a text that the script holds exactly once, in this order.
    Parts(MaxLen<RefVec<'i, TextPart<'i>>, EDIT_PARTS_MAX>),
}

/// One place of a [TextChange].
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TextPart<'i> {
    /// The text there now.
    pub old: MaxLen<&'i str, SCRIPT_TEXT_MAX>,
    /// The text in its place.
    pub new: MaxLen<&'i str, SCRIPT_TEXT_MAX>,
}
