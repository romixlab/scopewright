//! The windows a layout keeps (PLAT-8): each project shown in an OS window of its own, by its saved path, and where
//! the window was. A save takes them from the frame before; a load opens each project in a window again.
//!
//! The arrangement is a JSON object: `{"windows": [{"project": "/path/to/a.wwt", "rect": [x, y, width, height]}]}`,
//! the rect in points on the desktop and left out where the system did not say. A project never saved has no path
//! and stays out.

use eframe::egui;
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};

use crate::project_window::Placed;

/// The shell's arrangement in a layout, in the shell's own form.
type Arrangement = Value;

/// The most project windows a layout keeps and a load opens; the rest stay out.
pub(crate) const KEPT_WINDOWS_MAX: usize = sw_commands::WINDOWS_MAX;

/// A project window as a layout keeps it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Kept {
    /// The project's saved path.
    pub(crate) project: String,
    /// Where the window was.
    pub(crate) rect: Option<Placed>,
}

/// The arrangement of `kept`.
fn arrangement(kept: &[Kept]) -> Arrangement {
    let windows = kept.iter().take(KEPT_WINDOWS_MAX).map(|kept| match kept.rect {
        Some(r) => json!({"project": kept.project, "rect": [r.min.x, r.min.y, r.width(), r.height()]}),
        None => json!({"project": kept.project}),
    });
    json!({ "windows": windows.collect::<Vec<_>>() })
}

/// The project windows `arrangement` keeps; an entry it cannot read stays out.
pub(crate) fn kept(arrangement: &Arrangement) -> Vec<Kept> {
    let windows = arrangement.get("windows").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    windows.iter().filter_map(read_kept).take(KEPT_WINDOWS_MAX).collect()
}

/// One entry of the arrangement's windows.
fn read_kept(entry: &Value) -> Option<Kept> {
    let project = entry.get("project")?.as_str()?.to_owned();
    let rect = entry.get("rect").and_then(Value::as_array).and_then(|rect| {
        let numbers: Vec<f32> = rect.iter().filter_map(Value::as_f64).map(|n| n as f32).collect();
        match numbers[..] {
            [x, y, width, height] if width > 0.0 && height > 0.0 => {
                Some(egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width, height)))
            }
            _ => None,
        }
    });
    Some(Kept { project, rect })
}

/// What the app and its arranger share.
#[derive(Default)]
struct Shared {
    /// The project windows as of the last frame.
    shown: Vec<Kept>,
    /// The windows a load asked for, until the next frame takes them.
    asked: Option<Vec<Kept>>,
}

/// The app's side: it tells the windows each frame and takes what a load asked for.
pub(crate) struct Arrangements {
    shared: Arc<Mutex<Shared>>,
}

impl Arrangements {
    /// The app's side, and the arranger to give the session's commands, which wakes `ctx` on a load.
    pub(crate) fn new(ctx: &egui::Context) -> (Self, Arc<dyn sw_commands::Arranger>) {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let arranger = WindowsArranger { shared: Arc::downgrade(&shared), ctx: ctx.clone() };
        (Self { shared }, Arc::new(arranger))
    }

    /// The project windows shown now.
    pub(crate) fn tell(&self, shown: Vec<Kept>) {
        if let Ok(mut shared) = self.shared.lock() {
            shared.shown = shown;
        }
    }

    /// The windows a load asked for since the last call.
    pub(crate) fn take(&self) -> Option<Vec<Kept>> {
        self.shared.lock().ok()?.asked.take()
    }
}

/// The session's side: a layout's save and load reach the app's windows through it.
struct WindowsArranger {
    shared: Weak<Mutex<Shared>>,
    ctx: egui::Context,
}

impl sw_commands::Arranger for WindowsArranger {
    fn arrangement(&self) -> Pin<Box<dyn Future<Output = Option<Arrangement>> + Send + 'static>> {
        let shown = self.shared.upgrade().and_then(|shared| shared.lock().ok().map(|shared| arrangement(&shared.shown)));
        Box::pin(async move { shown })
    }

    fn arrange(&self, arrangement: Arrangement) {
        let Some(shared) = self.shared.upgrade() else { return };
        if let Ok(mut shared) = shared.lock() {
            shared.asked = Some(kept(&arrangement));
        }
        self.ctx.request_repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_arrangement_reads_back_its_windows() {
        let shown = vec![
            Kept {
                project: "/p/a.wwt".to_owned(),
                rect: Some(egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(800.0, 600.0))),
            },
            Kept { project: "/p/b.wwt".to_owned(), rect: None },
        ];
        assert_eq!(kept(&arrangement(&shown)), shown);
    }

    #[test]
    fn an_entry_without_a_project_stays_out() {
        let read = kept(&json!({"windows": [{"rect": [0, 0, 1, 1]}, {"project": "/p/a.wwt", "rect": [0, 0, 0, 5]}]}));
        assert_eq!(
            read,
            vec![Kept { project: "/p/a.wwt".to_owned(), rect: None }],
            "a rect without room is left out too"
        );
        assert!(kept(&json!({"page": "devices"})).is_empty(), "an arrangement of the shell alone keeps no window");
    }
}
