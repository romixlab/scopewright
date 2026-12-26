//! `session.looks`: which script of the project shows the items of a track (SCR-12).

use crate::SessionError;
use sw_api_types::TrackId;
use sw_script_api::{SCRIPT_NAME_MAX, ScriptId};
use ww_api::prelude::*;

/// Most tracks [LooksApi::list] tells of.
pub const LOOKS_MAX: usize = 256;
/// Longest text of a [LookState].
pub const LOOK_WHY_MAX: usize = 1_000;

/// The looks of the caller's session. A look is a script whose `used_as` is `Look`: it says the label, the colour, the row, the
/// value and the card of each item. It is written and changed as any script, with `scripts.create` and `scripts.edit`.
#[ww_trait(local = "Looks")]
pub trait LooksApi {
    /// The tracks a script is chosen for, at most [LOOKS_MAX], and whether it shows them: check it after a choice and
    /// after a picture of the lane, as a look runs only once its lane is drawn.
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, TrackLookInfo<'i>>, LOOKS_MAX>, SessionError>;

    /// Has `script` show the items of `track`, in every run of it, in place of the look it had. Chosen again after it
    /// failed, it runs again. Kept with the project, and undone as any edit.
    #[effect(edit)]
    fn choose(track: TrackId, script: ScriptId) -> Result<(), SessionError>;

    /// Shows the items of `track` by their plain fields again. Undone as any edit.
    #[effect(edit)]
    fn clear(track: TrackId) -> Result<(), SessionError>;
}

/// The look chosen for a track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct TrackLookInfo<'i> {
    /// The track.
    pub track: TrackId,
    /// The script.
    pub script: ScriptId,
    /// Its name in the project; `None` once it is gone.
    pub name: Option<MaxLen<&'i str, SCRIPT_NAME_MAX>>,
    /// Whether it shows the items.
    pub state: LookState<'i>,
}

/// Whether a look shows the items of its track.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum LookState<'i> {
    /// It does, or will once the lane is drawn.
    Shows,
    /// It does not, and the lane shows the plain fields: the script waits for a first Run, is gone or of an older version.
    Waits {
        /// Which, in words.
        why: MaxLen<&'i str, LOOK_WHY_MAX>,
    },
    /// It failed or passed a limit, and the lane shows the plain fields until its text changes or it is chosen again.
    Failed {
        /// At what, with the line where it has one.
        why: MaxLen<&'i str, LOOK_WHY_MAX>,
    },
}

/// `Looks`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Looks, LooksDyn};
