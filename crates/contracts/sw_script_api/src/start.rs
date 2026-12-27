//! `scripts.start`: the script this PC plays on the start page, without a click (SCR-13).
//!
//! It belongs to the PC and to no project, so nothing that came with a project file runs by itself. It works on a stage of
//! its own that is never saved, and may call only what is on a closed list.

use crate::{FINDINGS_MAX, Finding, SCRIPT_TEXT_MAX, ScriptsError};
use ww_api::prelude::*;

/// Commands on the start page's script of this PC.
#[ww_trait(local = "Start")]
pub trait StartApi {
    /// Which start page plays, and the person's own text.
    #[effect(read)]
    fn get() -> Result<StartPage<'i>, ScriptsError>;

    /// What stands against `text` as a start page: its errors, and each command a start page may not call, with its line
    /// and the reason.
    #[effect(read)]
    fn check(text: MaxLen<&'i str, SCRIPT_TEXT_MAX>) -> Result<MaxLen<RefVec<'i, Finding<'i>>, FINDINGS_MAX>, ScriptsError>;

    /// Plays `text` on a stage of its own.
    #[effect(job)]
    fn try_out(text: MaxLen<&'i str, SCRIPT_TEXT_MAX>) -> Result<(), ScriptsError>;

    /// Uses this start page from now on. Persons alone may call it.
    #[effect(persist)]
    fn set(page: StartChoice<'i>) -> Result<(), ScriptsError>;
}

/// The start page of this PC.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct StartPage<'i> {
    /// Which one plays.
    pub plays: StartPlays,
    /// The person's own text, kept also while another one plays.
    pub own: Option<MaxLen<&'i str, SCRIPT_TEXT_MAX>>,
}

/// Which start page plays.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum StartPlays {
    /// The one that comes with the app.
    Shipped,
    /// The person's own.
    Own,
    /// None: a plain page.
    Plain,
}

/// A start page to use.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum StartChoice<'i> {
    /// The one that comes with the app.
    Shipped,
    /// This text.
    Own(MaxLen<&'i str, SCRIPT_TEXT_MAX>),
    /// None: a plain page.
    Plain,
}

/// `Start`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Start, StartDyn};
