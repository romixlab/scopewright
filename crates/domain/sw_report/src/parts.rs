//! The versions and the log lines.

use vhrd_report::{Body, Field, Kind, Part};

use crate::Names;

/// The id of the part with the last log lines.
pub const LOG: &str = "log";
/// Most log lines of a report, the newest.
pub const LOG_LINES_MAX: usize = 200;
/// Most bytes of them together.
pub const LOG_BYTES_MAX: usize = 64 << 10;

/// What the app runs as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Versions {
    /// The app's version.
    pub app: String,
    /// The commit it was built from.
    pub commit: String,
    /// The system and its version.
    pub system: String,
    /// The GPU, as its driver names it; `None` where none draws.
    pub gpu: Option<String>,
    /// What it draws with: Vulkan, Metal, OpenGL.
    pub renderer: Option<String>,
}

/// The fields of the versions, which a public issue shows too.
pub fn versions(versions: Versions) -> Vec<Field> {
    let Versions { app, commit, system, gpu, renderer } = versions;
    let rows = [
        ("Version", Some(app)),
        ("Commit", Some(commit)),
        ("System", Some(system)),
        ("GPU", gpu),
        ("Renderer", renderer),
    ];
    rows.into_iter()
        .filter_map(|(name, value)| value.map(|value| Field { name: name.to_owned(), value }))
        .collect()
}

/// The newest of `lines`, oldest first, with this PC's names replaced. A line may hold line breaks.
pub fn log(lines: &[String], names: &Names) -> Part {
    let mut kept: Vec<String> = Vec::new();
    let mut taken = 0;
    for line in lines.iter().rev().take(LOG_LINES_MAX) {
        let line = names.replace(line);
        taken += line.len();
        if taken > LOG_BYTES_MAX {
            break;
        }
        kept.push(line);
    }
    kept.reverse();
    Part::new(LOG, "Last log lines", Kind::Plain, Body::Lines(kept))
}
