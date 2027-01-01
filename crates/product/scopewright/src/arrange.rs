//! The arrangements a layout and a project keep (PLAT-9, PLAT-8), which the session asks for at a save and hands over
//! at a load or an open. The session asks on a task of its own; the app answers at its next frame.
//!
//! A layout's arrangement is a JSON object: `{"windows": [{"project": "/path/to/a.wwt", "rect": [x, y, width,
//! height]}], "shell": {...}}`. Each project shown in an OS window of its own is kept by its saved path, with the rect
//! in points on the desktop, left out where the system did not say; a project never saved stays out. `shell` holds the
//! tiles of the project in front in the main window, as `ve_app`'s `Shell::arrangement_of` gives them: a load lays out
//! the project in front then, and leaves the others' tiles.
//!
//! A project's arrangement is an [OwnLayout](crate::own_layout::OwnLayout).

use eframe::egui;
use futures_channel::oneshot;
use serde_json::{Value, json};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, Weak};
use sw_api::sw_api_types::SessionId;
use ve_native::WindowCx;

use crate::monitors::{self, Screens};
use crate::own_layout;
use crate::project_window::{Kept, Placed, ProjectWindow};
use crate::window::Window;

/// The shell's arrangement in a layout, in the shell's own form.
type Arrangement = Value;

/// An arrangement on its way from the app's next frame.
type Answer = Pin<Box<dyn Future<Output = Option<Arrangement>> + Send + 'static>>;

/// The most project windows a layout keeps and a load opens; the rest stay out.
pub(crate) const KEPT_WINDOWS_MAX: usize = sw_commands::WINDOWS_MAX;

/// Most asks for an arrangement waiting for a frame: a save of each open project and a layout's.
const WANTED_MAX: usize = sw_commands::WINDOWS_MAX + 1;

/// Most projects opened anew whose arrangements wait to be laid out: one per open session.
pub(crate) const PROJECTS_MAX: usize = sw_commands::WINDOWS_MAX;

/// The project windows `arrangement` keeps; an entry it cannot read stays out.
pub(crate) fn kept(arrangement: &Arrangement) -> Vec<Kept> {
    let windows = arrangement.get("windows").and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
    windows.iter().filter_map(read_kept).take(KEPT_WINDOWS_MAX).collect()
}

/// One entry of the arrangement's windows.
fn read_kept(entry: &Value) -> Option<Kept> {
    let project = entry.get("project")?.as_str()?.to_owned();
    Some(Kept { project, rect: entry.get("rect").and_then(read_rect) })
}

/// The window's rect `value` keeps as `[x, y, width, height]`; `None` for one without room.
pub(crate) fn read_rect(value: &Value) -> Option<Placed> {
    let numbers: Vec<f32> = value.as_array()?.iter().filter_map(Value::as_f64).map(|n| n as f32).collect();
    match numbers[..] {
        [x, y, width, height] if width > 0.0 && height > 0.0 => Some(Placed::from_min_size(egui::pos2(x, y), egui::vec2(width, height))),
        _ => None,
    }
}

/// `rect` as [read_rect] reads it.
pub(crate) fn write_rect(rect: Placed) -> Value {
    json!([rect.min.x, rect.min.y, rect.width(), rect.height()])
}

/// The arrangement of the project windows `kept` beside the main window's `shell`.
fn arrangement(kept: &[Kept], shell: Option<Arrangement>) -> Arrangement {
    let windows = kept.iter().take(KEPT_WINDOWS_MAX).map(|kept| match kept.rect {
        Some(r) => json!({"project": kept.project, "rect": write_rect(r)}),
        None => json!({"project": kept.project}),
    });
    json!({ "windows": windows.collect::<Vec<_>>(), "shell": shell })
}

/// The main window's tiles `arrangement` keeps; `None` for one that keeps the project windows alone.
pub(crate) fn shell_of(arrangement: &Arrangement) -> Option<Arrangement> {
    arrangement.get("shell").filter(|shell| !shell.is_null()).cloned().map(of_this_version)
}

/// The version of a shell's arrangement whose pages belong to no owner, which Scopewright 0.35 and older saved.
const OWNERLESS: u64 = 3;

/// `shell`, an arrangement a project or a layout kept, in the form `ve_app` reads now: in an [OWNERLESS] one, its pages
/// become those of one owner. Another is left as it is.
pub(crate) fn of_this_version(mut shell: Arrangement) -> Arrangement {
    let version = shell.get_mut("version").and_then(|version| version.get_mut(0));
    let Some(version) = version.filter(|version| version.as_u64() == Some(OWNERLESS)) else {
        return shell;
    };
    *version = (OWNERLESS + 1).into();
    if let Some(desks) = shell.get_mut("desks") {
        *desks = json!({ "": desks.take() });
    }
    shell
}

/// What an ask for an arrangement wants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted {
    /// A layout's: the project windows and the tiles the main window shows.
    Layout,
    /// The project of a session: its tiles in the window that shows it.
    Project(SessionId),
}

/// An arrangement to lay out.
pub(crate) struct Asked {
    pub(crate) arrangement: Arrangement,
    /// Each open tile that it has as it is now stays the one it is; else all are built again.
    pub(crate) keeps_tiles: bool,
}

/// What the app and its arranger share.
#[derive(Default)]
struct Shared {
    /// The asks for an arrangement, until the next frame answers them.
    wanted: Vec<(Wanted, oneshot::Sender<Option<Arrangement>>)>,
    /// What a layout's load or its text asked for, until the next frame takes it.
    asked: Option<Asked>,
    /// The arrangements of projects opened anew, until the next frame takes them.
    projects: Vec<(SessionId, Arrangement)>,
}

/// The app's side: it answers the asks for arrangements at each frame and takes what a load or an open handed over.
pub(crate) struct Arrangements {
    shared: Arc<Mutex<Shared>>,
    screens: Screens,
}

impl Arrangements {
    /// The app's side, and the arranger to give the session's commands, which wakes the window `cc` at each ask.
    pub(crate) fn new(cc: &WindowCx<'_>) -> (Self, Arc<dyn sw_commands::Arranger>) {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let arranger = WindowsArranger { shared: Arc::downgrade(&shared), ctx: cc.egui_ctx.clone() };
        (Self { shared, screens: Screens::of(cc) }, Arc::new(arranger))
    }

    /// The arrangement a layout's load or its text asked for since the last call, its windows on the monitors of now.
    pub(crate) fn take(&self, ctx: &egui::Context) -> Option<Asked> {
        let mut asked = self.shared.lock().ok()?.asked.take()?;
        monitors::bring_back(&mut asked.arrangement, &self.screens.now(ctx));
        Some(asked)
    }

    /// Answers each ask since the last frame: a layout's with the tiles `main` shows and what the `windows` of projects told
    /// of themselves, a project's with its tiles, from its own window when it has one.
    pub(crate) fn answer(&self, main: &Window, windows: &[ProjectWindow]) {
        let Some(wanted) = self.shared.lock().ok().map(|mut shared| std::mem::take(&mut shared.wanted)) else {
            return;
        };
        for (wanted, answer) in wanted {
            let arrangement = match wanted {
                Wanted::Layout => {
                    let kept: Vec<Kept> = windows.iter().filter_map(ProjectWindow::kept).collect();
                    Some(arrangement(&kept, main.desk_shown()))
                }
                Wanted::Project(id) => match windows.iter().find(|window| window.shows(id)) {
                    Some(window) => {
                        // the window has the tiles, so it answers; without room for that the ask ends unanswered
                        let link = window.linked();
                        let _has_room = window.order(move |window| {
                            let rect = link.lock().rect;
                            let _unheard = answer.send(own_layout::in_own(id, window, rect));
                        });
                        continue;
                    }
                    None => own_layout::in_main(id, main),
                },
            };
            // An ask that stopped waiting dropped its receiver: there is no one to tell.
            let _unheard = answer.send(arrangement);
        }
    }

    /// The arrangements of the projects opened anew since the last call, each with its session.
    pub(crate) fn take_projects(&self) -> Vec<(SessionId, Arrangement)> {
        self.shared.lock().map(|mut shared| std::mem::take(&mut shared.projects)).unwrap_or_default()
    }
}

/// The session's side: a layout's or a project's save and load reach the app's windows through it.
struct WindowsArranger {
    shared: Weak<Mutex<Shared>>,
    ctx: egui::Context,
}

impl WindowsArranger {
    /// What `wanted` wants, answered at the next frame; `None` once the app is gone, or past [WANTED_MAX] asks.
    fn ask(&self, wanted: Wanted) -> Answer {
        let (answer, answered) = oneshot::channel();
        let asked = self.shared.upgrade().is_some_and(|shared| {
            shared.lock().is_ok_and(|mut shared| {
                let room = shared.wanted.len() < WANTED_MAX;
                if room {
                    shared.wanted.push((wanted, answer));
                }
                room
            })
        });
        self.ctx.request_repaint();
        Box::pin(async move { if asked { answered.await.ok().flatten() } else { None } })
    }

    /// Hands `change` the shared state and wakes the app for it.
    fn hand(&self, change: impl FnOnce(&mut Shared)) {
        let Some(shared) = self.shared.upgrade() else { return };
        if let Ok(mut shared) = shared.lock() {
            change(&mut shared);
        }
        self.ctx.request_repaint();
    }
}

impl sw_commands::Arranger for WindowsArranger {
    fn arrangement(&self) -> Answer {
        self.ask(Wanted::Layout)
    }

    fn arrange(&self, arrangement: Arrangement) {
        self.hand(|shared| shared.asked = Some(Asked { arrangement, keeps_tiles: false }));
    }

    fn arrange_kept(&self, arrangement: Arrangement) {
        self.hand(|shared| shared.asked = Some(Asked { arrangement, keeps_tiles: true }));
    }

    fn project_arrangement(&self, id: SessionId) -> Answer {
        self.ask(Wanted::Project(id))
    }

    fn arrange_project(&self, id: SessionId, arrangement: Arrangement) {
        self.hand(|shared| {
            shared.projects.retain(|(held, _)| *held != id);
            shared.projects.push((id, arrangement));
            let over = shared.projects.len().saturating_sub(PROJECTS_MAX);
            shared.projects.drain(..over);
        });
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
        let arranged = arrangement(&shown, Some(json!({"desks": {}})));
        assert_eq!(kept(&arranged), shown);
        assert_eq!(shell_of(&arranged), Some(json!({"desks": {}})), "the main window's shell beside them");
        assert_eq!(shell_of(&arrangement(&shown, None)), None, "a shell that could not be read stays out");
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
