//! Opening a file: File, Open asks for a project; File, Import asks for a sound file (Audio…) or names the importer
//! not built yet (CSV, pcap, a device's log). The Timeline page's own two buttons, and a file dropped on the window,
//! open or import at once by the file's kind (FILE-3).
//!
//! Every way that can run sends the command `session.open_file`, through the gate as the person at the window: it
//! opens a project or reads a sound file by the path's extension, whatever dialog or drop it came from. A file
//! dropped where the timeline's pointer is starts at the time under the pointer; one dropped elsewhere starts at the
//! time its own header says, else now. A dialog is a [Picker]: the app's is the system's file dialog, a test's one
//! that answers a path.
//!
//! A sound file is read as a session job, shown among the bottom bar's jobs until it ends (FILE-2). One whose samples
//! take at least `session.import_spill_bytes`, opened into a session in RAM, first asks on the bar whether the
//! session spills to disk before it is read.

mod asks;
mod model;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod reads;

use crate::notice::Notice;
use asks::{Answer, Asks};
use model::{Done, Pick};
use reads::Reads;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_api_types::SessionTime;
use sw_api::sw_session_api::{ChangeKind, FileOpened, Spill};
use sw_panels::{Api, Changes};
use ve_basics::actions::Action;
use ve_basics::calls::{Calls, Feed};
use ve_dash::{Item, Jobs};
use ve_theme::Tone;
use wire_weaver::call::BoxFuture;

pub use asks::{DONT_OPEN, KEEP_IN_RAM, SPILL_FIRST};

#[cfg(not(target_arch = "wasm32"))]
pub use native::Dialog;

/// The File menu's Open: a project, asked for in a dialog.
pub const OPEN: &str = "session.open_file";
/// The File, Import menu's Audio…: a sound file, asked for in a dialog.
pub const IMPORT_AUDIO: &str = "session.import_audio";
/// The File, Import menu's CSV…: not built yet.
pub const IMPORT_CSV: &str = "session.import_csv";
/// The File, Import menu's pcap…: not built yet.
pub const IMPORT_PCAP: &str = "session.import_pcap";
/// The File, Import menu's device log…: not built yet.
pub const IMPORT_LOG: &str = "session.import_log";

/// Why a dialog cannot ask: the web build has no file to give a path of.
pub const NO_DIALOG: &str = "The web build opens no file by a path";
/// Why Import, CSV… cannot run: FILE-1 is not built yet.
pub const NO_CSV: &str = "FILE-1 csv-import is not built yet: no CSV importer for CAN or I2C captures";
/// Why Import, pcap… cannot run: NET-1 is not built yet.
pub const NO_PCAP: &str = "NET-1 pcap-import is not built yet: no network capture importer";
/// Why Import, device log… cannot run: not built yet.
pub const NO_LOG: &str = "Not built yet: no importer for a device's own saved log";

/// What a dialog is asked to pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    /// A project (.wwt).
    Project,
    /// A sound file (WAV, FLAC).
    Audio,
}

/// The File menu's Open, and its Import submenu.
pub fn actions() -> [Action; 5] {
    [
        Action::new(OPEN, "Open file")
            .group("File")
            .order(10)
            .keys(&["Ctrl+O"])
            .help("Open a project (.wwt) as the session: pick it in a dialog"),
        Action::new(IMPORT_AUDIO, "Audio…")
            .group("File/Import")
            .order(11)
            .help("Import a sound file (WAV, FLAC) as a track of the session: pick it in a dialog"),
        Action::new(IMPORT_CSV, "CSV…")
            .group("File/Import")
            .order(12)
            .help("Import CAN or I2C captures from a CSV file"),
        Action::new(IMPORT_PCAP, "pcap…")
            .group("File/Import")
            .order(13)
            .help("Import a network capture (pcap, pcapng)"),
        Action::new(IMPORT_LOG, "Device log…")
            .group("File/Import")
            .order(14)
            .help("Import a device's own saved log"),
    ]
}

/// What asks the person for a path: the system's file dialog, or a test's answer.
pub trait Picker: Send + Sync {
    /// Asks for a file of `kind`; `None` when the person closed the dialog without a pick.
    fn pick(&self, kind: PickKind) -> BoxFuture<'static, Option<PathBuf>>;
}

/// The opening of files: the dialogs, the drops, the commands that follow them and the reads they start.
pub struct Files {
    api: Api,
    picker: Option<Arc<dyn Picker>>,
    calls: Calls<Done>,
    /// The reads' jobs, read again when the session's jobs change, and their cancels.
    feed: Feed<Done, Changes>,
    asks: Asks,
    reads: Reads,
    notices: Vec<Notice>,
}

impl Files {
    /// The opening of the session of `api`, the command API behind its gate, asking through `picker`; with none,
    /// only a drop opens.
    pub fn new(api: Api, picker: Option<Arc<dyn Picker>>) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), |what| matches!(what, ChangeKind::Jobs)),
            api,
            picker,
            calls: Calls::new(),
            asks: Asks::default(),
            reads: Reads::default(),
            notices: Vec::new(),
        }
    }

    /// Asks for a file through `picker` from now on, such as a test's answer.
    pub fn use_picker(&mut self, picker: Arc<dyn Picker>) {
        self.picker = Some(picker);
    }

    /// Why a dialog cannot ask now, or `None` when it can.
    pub fn blocked(&self) -> Option<&'static str> {
        self.picker.is_none().then_some(NO_DIALOG)
    }

    /// Runs the action `id` of [actions]; returns whether it was one of them.
    pub fn fire(&mut self, id: &str) -> bool {
        match id {
            OPEN => self.ask_project(),
            IMPORT_AUDIO => self.ask_audio(),
            _ => return false,
        }
        true
    }

    /// Asks the person for a project and opens it.
    pub fn ask_project(&mut self) {
        self.ask(PickKind::Project);
    }

    /// Asks the person for a sound file and imports it.
    pub fn ask_audio(&mut self) {
        self.ask(PickKind::Audio);
    }

    /// Asks the person for a file of `kind` and opens it.
    fn ask(&mut self, kind: PickKind) {
        let Some(picker) = self.picker.clone() else {
            return self.notice(Tone::Warn, NO_DIALOG.to_owned());
        };
        self.start(model::open(self.api.clone(), Pick::Ask(picker, kind), (None, Spill::Ask)));
    }

    /// Opens `path`, starting a sound at `at` when it is known: the time under the pointer.
    pub fn open(&mut self, path: PathBuf, at: Option<SessionTime>) {
        self.start(model::open(self.api.clone(), Pick::Path(path), (at, Spill::Ask)));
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

    /// Takes the answers of the opens that finished and the state of the reads, showing each read in `jobs`; sends
    /// the cancels asked for there. Never blocks. Call it once per frame.
    pub fn poll(&mut self, ctx: &egui::Context, jobs: &Jobs) {
        for done in self.calls.poll(ctx) {
            self.done(ctx, jobs, done);
        }
        let (api, read) = (self.api.clone(), self.reads.jobs());
        for done in self.feed.poll(ctx, || model::jobs(api, read)) {
            self.done(ctx, jobs, done);
        }
        for job in self.reads.take_stops() {
            if self.feed.send(model::cancel(self.api.clone(), job)).is_err() {
                self.notice(Tone::Crit, "A read was not cancelled: too many commands wait".to_owned());
            }
        }
    }

    /// The bottom bar's items: the question of each large file that waits for an answer.
    pub fn bar_items(&self) -> Vec<Item> {
        self.asks.items()
    }

    /// Takes the bottom bar's click on `clicked`; returns whether it answered a question.
    pub fn answer(&mut self, clicked: &str) -> bool {
        let Some((ask, answer)) = self.asks.answer(clicked) else {
            return false;
        };
        if let Answer::Open(spill) = answer {
            self.start(model::open(self.api.clone(), Pick::Path(ask.file), (ask.at, spill)));
        }
        true
    }

    /// The notices since the last call: what opened, and what did not.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    fn done(&mut self, ctx: &egui::Context, jobs: &Jobs, done: Done) {
        match done {
            Done::Cancelled | Done::Stopped { result: Ok(()), .. } => {}
            Done::Opened { file, at, result: Ok(opened) } => self.opened(ctx, jobs, file, (at, opened)),
            Done::Opened { file, result: Err(error), .. } => self.notice(Tone::Crit, format!("{} was not opened: {error}", name(&file))),
            Done::Jobs(read) => {
                for (job, listed) in read {
                    let notice = self.reads.update(job, listed);
                    self.notices.extend(notice);
                }
            }
            Done::Stopped { job, result: Err(error) } => self.notice(Tone::Crit, format!("Job {} was not cancelled: {error}", job.0)),
        }
    }

    fn opened(&mut self, ctx: &egui::Context, jobs: &Jobs, file: PathBuf, (at, opened): (Option<SessionTime>, FileOpened)) {
        let name = name(&file);
        match opened {
            FileOpened::Project(_) => self.notice(Tone::Good, format!("Opened the project {name}")),
            FileOpened::Sound(opened) => {
                if self.reads.push(jobs, file, opened) {
                    self.feed.read_within(ctx, Duration::ZERO);
                } else {
                    let text = format!("{name} is read, but not shown: {} reads are shown already", reads::READS_MAX);
                    self.notice(Tone::Warn, text);
                }
            }
            FileOpened::SpillAsked { bytes } => {
                if !self.asks.push(file, at, bytes) {
                    let text = format!("{name} was not opened: {} files wait for an answer", asks::ASKS_MAX);
                    self.notice(Tone::Crit, text);
                }
            }
            FileOpened::Unknown(_) => self.notice(Tone::Good, format!("Opened {name}")),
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
