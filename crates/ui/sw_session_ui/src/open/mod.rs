//! Opening a file: File, Open and the Timeline page's Open button ask the person for a sound file or a project, and a
//! file dropped on the window opens at once (FILE-3).
//!
//! Every way is the command `session.open_file`, sent through the gate as the person at the window. A file dropped
//! where the timeline's pointer is starts at the time under the pointer; one dropped elsewhere starts at the time its
//! own header says, else now. A dialog is a [Picker]: the app's is the system's file dialog, a test's one that answers
//! a path.

mod model;
#[cfg(not(target_arch = "wasm32"))]
mod native;

use crate::keep::Notice;
use model::{Done, Pick};
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::{FileOpened, OpenedFile};
use sw_panels::Api;
use ve_basics::actions::Action;
use ve_basics::calls::Calls;
use ve_theme::Tone;
use wire_weaver::call::BoxFuture;

#[cfg(not(target_arch = "wasm32"))]
pub use native::Dialog;

/// The File menu's Open: a sound file or a project, asked for in a dialog.
pub const OPEN: &str = "session.open_file";

/// Why a dialog cannot ask: the web build has no file to give a path of.
pub const NO_DIALOG: &str = "The web build opens no file by a path";

/// The File menu's Open.
pub fn action() -> Action {
    Action::new(OPEN, "Open file").group("File").order(10).keys(&["Ctrl+O"]).help(
        "Open a sound file (WAV, FLAC) as a track of the session, or a project (.wwt): pick it in a dialog that lists sound files first",
    )
}

/// What asks the person for a path: the system's file dialog, or a test's answer.
pub trait Picker: Send + Sync {
    /// Asks for a sound file or a project; `None` when the person closed the dialog without a pick.
    fn pick(&self) -> BoxFuture<'static, Option<PathBuf>>;
}

/// The opening of files: the dialogs, the drops and the commands that follow them.
pub struct Files {
    api: Api,
    picker: Option<Arc<dyn Picker>>,
    calls: Calls<Done>,
    notices: Vec<Notice>,
}

impl Files {
    /// The opening of the session of `api`, the command API behind its gate, asking through `picker`; with none,
    /// only a drop opens.
    pub fn new(api: Api, picker: Option<Arc<dyn Picker>>) -> Self {
        Self { api, picker, calls: Calls::new(), notices: Vec::new() }
    }

    /// Why a dialog cannot ask now, or `None` when it can.
    pub fn blocked(&self) -> Option<&'static str> {
        self.picker.is_none().then_some(NO_DIALOG)
    }

    /// Runs the action `id` of [action]; returns whether it was that one.
    pub fn fire(&mut self, id: &str) -> bool {
        let fires = id == OPEN;
        if fires {
            self.ask();
        }
        fires
    }

    /// Asks the person for a file and opens it.
    pub fn ask(&mut self) {
        let Some(picker) = self.picker.clone() else {
            return self.notice(Tone::Warn, NO_DIALOG.to_owned());
        };
        self.start(model::open(self.api.clone(), Pick::Ask(picker), None));
    }

    /// Opens `path`, starting a sound at `at` when it is known: the time under the pointer.
    pub fn open(&mut self, path: PathBuf, at: Option<SessionTime>) {
        self.start(model::open(self.api.clone(), Pick::Path(path), at));
    }

    /// Opens each file dropped on the window since the last frame; `at` says the time under the pointer.
    pub fn take_drops(&mut self, ctx: &egui::Context, at: impl Fn(egui::Pos2) -> Option<SessionTime>) {
        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let time = ctx.input(|input| input.pointer.hover_pos()).and_then(at);
        for file in dropped {
            self.open(file.path().to_path_buf(), time);
        }
    }

    /// Takes the answers of the opens that finished; never blocks. Call it once per frame.
    pub fn poll(&mut self, ctx: &egui::Context) {
        for done in self.calls.poll(ctx) {
            match done {
                Done::Cancelled => {}
                Done::Opened { file, result: Ok(opened) } => self.opened(&file, opened),
                Done::Opened { file, result: Err(error) } => self.notice(Tone::Crit, format!("{} was not opened: {error}", name(&file))),
            }
        }
    }

    /// The notices since the last call: what opened, and what did not.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    fn opened(&mut self, file: &std::path::Path, opened: FileOpened) {
        let name = name(file);
        match opened {
            FileOpened::Project(_) => self.notice(Tone::Good, format!("Opened the project {name}")),
            FileOpened::Sound(OpenedFile { offer_own_tape: true, .. }) => {
                self.notice(
                    Tone::Good,
                    format!("Opened {name} on tape 1; it is large, `extract_tape` gives it a tape of its own"),
                );
            }
            FileOpened::Sound(_) | FileOpened::SpillAsked { .. } | FileOpened::Unknown(_) => self.notice(Tone::Good, format!("Opened {name}")),
        }
    }

    fn start(&mut self, call: impl std::future::Future<Output = Done> + Send + 'static) {
        if self.calls.start(call).is_err() {
            self.notice(Tone::Crit, "A file was not opened: too many opens wait".to_owned());
        }
    }

    fn notice(&mut self, tone: Tone, text: String) {
        self.notices.push(Notice { tone, text });
    }
}

/// The name of `file` for a notice.
fn name(file: &std::path::Path) -> String {
    file.file_name()
        .map_or_else(|| file.display().to_string(), |name| name.to_string_lossy().into_owned())
}
