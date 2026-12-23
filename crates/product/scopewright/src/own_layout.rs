//! The layout a project keeps as its own (PLAT-8): its tabs with their tiles, in the main window or in its own OS window.
//!
//! It is a JSON object: `{"tabs": {...}, "window": {"rect": [x, y, width, height], "shell": {...}}}`, each part left
//! out when the project has none. `tabs` and `shell` are in the shell's own form. A project saved by Scopewright 0.35 or
//! older may have both: tiles of its own in the main window beside those of its OS window.

use serde_json::{Map, Value, json};
use sw_api::sw_api_types::SessionId;

use crate::arrange::{of_this_version, read_rect, write_rect};
use crate::project_window::{Placed, ProjectWindow};
use crate::window::Window;

/// A project's own OS window as its layout keeps it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OwnWindow {
    /// Where the window was, where the system said.
    pub(crate) rect: Option<Placed>,
    /// Its shell's arrangement.
    pub(crate) shell: Value,
}

/// The layout a project keeps as its own.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct OwnLayout {
    /// The project's tabs in the main window.
    pub(crate) tabs: Option<Value>,
    /// The project's own OS window.
    pub(crate) window: Option<OwnWindow>,
}

impl OwnLayout {
    /// The layout `value` holds; a part it cannot read stays out.
    pub(crate) fn read(value: &Value) -> Self {
        let part = |value: &Value, key: &str| value.get(key).filter(|part| !part.is_null()).cloned();
        let window = value.get("window").and_then(|window| {
            let shell = of_this_version(part(window, "shell")?);
            Some(OwnWindow { rect: window.get("rect").and_then(read_rect), shell })
        });
        Self { tabs: part(value, "tabs").map(of_this_version), window }
    }

    /// The layout as [OwnLayout::read] reads it; `None` for one with no part.
    pub(crate) fn write(self) -> Option<Value> {
        let mut parts = Map::new();
        if let Some(tabs) = self.tabs {
            parts.insert("tabs".to_owned(), tabs);
        }
        if let Some(OwnWindow { rect, shell }) = self.window {
            let window = match rect {
                Some(rect) => json!({"rect": write_rect(rect), "shell": shell}),
                None => json!({"shell": shell}),
            };
            parts.insert("window".to_owned(), window);
        }
        (!parts.is_empty()).then_some(Value::Object(parts))
    }
}

/// The layout session `id`'s project has now in `main` and `windows`; `None` when nothing shows the project.
pub(crate) fn of(id: SessionId, main: &Window, windows: &[ProjectWindow]) -> Option<Value> {
    let layout = match windows.iter().find(|window| window.shows(id)) {
        Some(window) => {
            let shell = window.window().tabs_of(id)?;
            OwnLayout {
                tabs: None,
                window: Some(OwnWindow { rect: window.rect(), shell }),
            }
        }
        None => OwnLayout { tabs: main.tabs_of(id), window: None },
    };
    layout.write()
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    #[test]
    fn a_layout_reads_back_its_parts() {
        let rect = Placed::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(800.0, 600.0));
        let window = OwnWindow { rect: Some(rect), shell: json!({"desks": {}}) };
        for layout in [
            OwnLayout { tabs: Some(json!({"desks": {}})), window: None },
            OwnLayout { tabs: None, window: Some(window.clone()) },
            OwnLayout {
                tabs: Some(json!({"desks": {}})),
                window: Some(OwnWindow { rect: None, ..window }),
            },
        ] {
            let written = layout.clone().write().expect("a part");
            assert_eq!(OwnLayout::read(&written), layout);
        }
        assert_eq!(OwnLayout::default().write(), None, "nothing shown keeps nothing");
    }

    #[test]
    fn a_window_without_a_shell_stays_out() {
        assert_eq!(OwnLayout::read(&json!({"window": {"rect": [0, 0, 1, 1]}, "tabs": null})), OwnLayout::default());
        assert_eq!(OwnLayout::read(&json!([1, 2])), OwnLayout::default(), "neither does another form");
    }
}
