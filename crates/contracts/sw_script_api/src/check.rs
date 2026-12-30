//! What the check of a script finds before it runs.

use crate::ScriptRevision;
use sw_api_types::{ActorId, Effects, PATH_MAX};
use ww_api::prelude::*;

/// Most errors and warnings one report holds.
pub const FINDINGS_MAX: usize = 64;
/// Most calls of commands one report lists.
pub const CALLS_MAX: usize = 256;
/// Most values one script declares as safe.
pub const SAFE_MAX: usize = 64;
/// Longest value a script declares as safe, in bytes of the script's language.
pub const SAFE_VALUE_MAX: usize = 256;
/// Longest message about a script, in bytes.
pub const MESSAGE_MAX: usize = 512;

/// A place in a script's text; the first line and the first character are 1.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord))]
pub struct TextPlace {
    /// The line.
    pub line: u32,
    /// The character in the line.
    pub column: u32,
}

/// What stopped a script, or would.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ScriptError<'i> {
    /// Where; `None` when it has no place in the text.
    pub at: Option<TextPlace>,
    /// What is wrong, with the values it met.
    pub message: MaxLen<&'i str, MESSAGE_MAX>,
}

/// How much a finding matters.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Severity {
    /// The script cannot run.
    Error,
    /// It runs, and probably does something else than meant.
    Warning,
}

/// One thing the check found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct Finding<'i> {
    /// How much it matters.
    pub severity: Severity,
    /// What and where.
    pub error: ScriptError<'i>,
}

/// A command a script calls.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CommandCall<'i> {
    /// Where the script calls it.
    pub at: TextPlace,
    /// Its path: `devices.pw0.plug.vbus_cycle`. `None` when the text does not name it: such a call asks when it is
    /// made, unless it only reads.
    pub path: Option<MaxLen<&'i str, PATH_MAX>>,
    /// Its effects; those of a call that is not named count as destructive, except a read of a value
    /// the check does not know, which counts as a read.
    pub effects: Effects,
    /// The agent that changed this line since the person last ran the script.
    pub changed_by: Option<ActorId>,
    /// The script did it in no run the person started here; false while they started none.
    pub is_new: bool,
}

/// A value a script declares as safe for a property, with `safe(#{ "PATH": VALUE })`.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct SafeValue<'i> {
    /// Where the script declares it.
    pub at: TextPlace,
    /// The property: `devices.pw0.plug.vbus_mode`.
    pub path: MaxLen<&'i str, PATH_MAX>,
    /// The value, as a script writes it: `"ForceOff"`, `q("3.3 V")`.
    pub value: MaxLen<&'i str, SAFE_VALUE_MAX>,
}

/// Names one list of the commands a script calls: another text or another list has another one.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, Hash))]
pub struct CallListId(pub u64);

/// What the check of a script found.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct CheckReport<'i> {
    /// The revision checked.
    pub revision: ScriptRevision,
    /// Its errors and warnings, by place.
    pub findings: MaxLen<RefVec<'i, Finding<'i>>, FINDINGS_MAX>,
    /// The commands it calls, by place.
    pub calls: MaxLen<RefVec<'i, CommandCall<'i>>, CALLS_MAX>,
    /// The values it declares as safe, in its order. The app sets those of the properties the run wrote, however the run
    /// ends. When the app or the PC dies nobody does: a device that guards its outputs sets its own (`guarded` of the run).
    pub safe: MaxLen<RefVec<'i, SafeValue<'i>>, SAFE_MAX>,
    /// Whether there are more findings or calls than the report holds.
    pub more: bool,
    /// Whether the person saw this list of commands, or a longer one, and ran the script with it.
    pub seen: bool,
    /// Names this list, for a run by a person who saw it.
    pub list: CallListId,
}
