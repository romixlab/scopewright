//! What a person's scripts may do without a question, and what they leave behind (SCR-1).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the scripts a person starts run. An agent's script always has the agent's own permissions.
///
/// The section is used whole or not at all: one a project file sets, or one with a key or a value this version does
/// not know, is held, and every risky command of a script then asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct ScriptsSettings {
    /// When a person is asked about the commands of a script of theirs.
    pub confirm: ConfirmScript,
    /// What happens to what a script switched on, once it ended.
    pub at_end: ScriptEnd,
}

/// When a person is asked about the commands of a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConfirmScript {
    /// Before a run whose list of commands is new or grew since the last one: the whole list, once.
    #[default]
    WhenNew,
    /// At each command that changes or drives something, as it is called.
    EachRisky,
    /// Never.
    Never,
}

/// What happens to what a script switched on, once it ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ScriptEnd {
    /// It stays on and is listed, each with a button that switches it off.
    #[default]
    ListLeftOn,
    /// The values from before the run are put back.
    PutBack,
    /// It stays on, and nothing is said.
    Nothing,
}

impl ScriptsSettings {
    /// The rules of a section that is held: each risky command asks.
    pub const HELD: Self = Self { confirm: ConfirmScript::EachRisky, at_end: ScriptEnd::ListLeftOn };
}
