//! Where an export's data comes from.

/// Where an export's data comes from, as its file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Origin {
    /// The project's name.
    pub project: String,
    /// The file the track was read from; `None` for a recorded one.
    pub file: Option<String>,
    /// The app's version.
    pub app: String,
}
