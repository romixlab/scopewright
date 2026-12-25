//! What undo steps over (DATA-1).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Which kinds of edits undo and redo leave alone.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct UndoSettings {
    /// The kinds of edits undo steps over, as a list: `["scripts", "settings"]`. An edit of one of them is stepped over
    /// whole and stays, and undo goes on to the one before it. The default is none.
    pub step_over: Vec<EditKind>,
}

impl UndoSettings {
    /// Whether undo steps over edits of `kind`.
    pub fn steps_over(&self, kind: EditKind) -> bool {
        self.step_over.contains(&kind)
    }
}

/// What an edit of a project changed. An edit is of one kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EditKind {
    /// Settings of the project.
    Settings,
    /// Tables, grids and files.
    Data,
    /// Scripts.
    Scripts,
    /// Comments, markers and notes.
    Notes,
    /// Tracks, lanes and everything else of the timeline.
    Timeline,
}

#[cfg(test)]
mod tests {
    use super::EditKind;
    use crate::tool;
    use vc_settings::Layer;

    #[test]
    fn undo_steps_over_nothing_unless_a_file_says_so() {
        let of = |file: &str| {
            let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
            assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
            loaded.settings.undo
        };
        assert!(!of("").steps_over(EditKind::Scripts));
        let undo = of("[undo]\nstep_over = [\"scripts\", \"settings\"]\n");
        assert!(undo.steps_over(EditKind::Scripts));
        assert!(!undo.steps_over(EditKind::Data));
    }
}
