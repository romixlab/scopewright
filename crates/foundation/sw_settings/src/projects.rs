//! How the window opens projects (PLAT-8).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// How the window opens projects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct ProjectsSettings {
    /// How a project similar to an open one opens: the same set of device and file track keys, Who tracks aside.
    pub similar_opens: SimilarOpens,
}

/// How a project similar to an open one opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SimilarOpens {
    /// In a tab of its own, as any other project.
    #[default]
    Tab,
    /// In a comparison with the similar one, on one timeline.
    Compare,
}
