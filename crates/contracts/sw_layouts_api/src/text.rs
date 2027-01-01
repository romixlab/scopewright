//! `layouts.text`: the layout of now as one text, a tree of windows, splits, tabs and tiles in KDL 2.0 (PLAT-9).
//!
//! A text is checked whole before it changes anything. What it asks for is done as one change, which [LayoutTextApi::undo]
//! takes back, and [LayoutTextApi::back] goes to the layout as it was before the first text.

use ww_api::prelude::*;

use crate::LAYOUT_PATH_MAX;

/// Longest text of a layout, in bytes.
pub const LAYOUT_TEXT_MAX: usize = 1 << 18;
/// Longest reason a text is refused for, in bytes.
pub const LAYOUT_TEXT_WHY_MAX: usize = 512;
/// Most projects told that a text left out.
pub const LAYOUT_TEXT_LEFT_OUT_MAX: usize = 64;

/// Commands on the layout of now as a text.
#[ww_trait(local = "LayoutText")]
pub trait LayoutTextApi {
    /// The layout of now as KDL: `page` holds `row`, `column`, `tabs` and `tile`, and a track is named by the role of its
    /// device and its path. The person is asked first while a tile is open that the caller does not see.
    #[effect(read)]
    fn get() -> Result<MaxLen<&'i str, LAYOUT_TEXT_MAX>, LayoutTextError<'i>>;

    /// Whether `text` is a layout, without a change: [LayoutTextError::Wrong] says the line of the first error.
    #[effect(read)]
    fn check(text: MaxLen<&'i str, LAYOUT_TEXT_MAX>) -> Result<(), LayoutTextError<'i>>;

    /// Arranges the windows as `text` says, as one change; a wrong text changes nothing. A tile whose number, state and frame
    /// are those of an open one stays that tile, and the playhead stays where it is. A terminal that does not run comes
    /// stopped, and the window of a project that is not open is left out. `widget` lines are only told, not read. The
    /// person is asked first while a tile is open that the caller does not see.
    #[effect(edit)]
    fn set(text: MaxLen<&'i str, LAYOUT_TEXT_MAX>) -> Result<LayoutTextSet<'i>, LayoutTextError<'i>>;

    /// Goes to the layout before the last [LayoutTextApi::set] or [LayoutTextApi::back], once.
    #[effect(edit)]
    fn undo() -> Result<(), LayoutTextError<'i>>;

    /// Goes to the layout as it was before the first [LayoutTextApi::set] since a layout was loaded.
    #[effect(edit)]
    fn back() -> Result<(), LayoutTextError<'i>>;
}

/// What became of a text.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct LayoutTextSet<'i> {
    /// The projects whose windows were left out, as they are not open; at most [LAYOUT_TEXT_LEFT_OUT_MAX].
    pub left_out: MaxLen<RefVec<'i, MaxLen<&'i str, LAYOUT_PATH_MAX>>, LAYOUT_TEXT_LEFT_OUT_MAX>,
}

/// Why the layout stays as it is.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum LayoutTextError<'i> {
    /// The text is no layout.
    Wrong {
        /// The line of the error, from 1.
        line: u32,
        /// The character in the line, from 1.
        column: u32,
        /// What is wrong there.
        why: MaxLen<&'i str, LAYOUT_TEXT_WHY_MAX>,
    },
    /// The layout of now is longer than a text may be.
    TooLong,
    /// There is no change by a text to take back.
    Nothing,
    /// The roles of the text are not taken: too many, or one that is no role.
    Roles,
    /// This session shows no window.
    NoWindow,
}
ww_api::api_error!(LayoutTextError<'i>);
#[cfg(feature = "std")]
ww_api::api_error!(LayoutTextErrorOwned);

// By hand until shrink_wrap's MaxLen has Display; then the derive's `display` writes it.
#[cfg(feature = "std")]
impl core::fmt::Display for LayoutTextErrorOwned {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let told = match self {
            Self::Wrong { line, column, why } => return write!(f, "line {line}, column {column}: {}", **why),
            Self::TooLong => "the layout is longer than a text may be",
            Self::Nothing => "there is no change by a text to take back",
            Self::Roles => "the roles of the text are not taken: too many, or one that is no role",
            Self::NoWindow => "this session shows no window",
            _ => "the layout stays, for a reason this program does not know",
        };
        f.write_str(told)
    }
}

/// `LayoutText`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{LayoutText, LayoutTextDyn};
