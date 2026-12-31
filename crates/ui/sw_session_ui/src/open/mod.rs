//! Opening a file: File, Open asks for a project; File, Import asks for a sound file (Audio…), for a network
//! capture (pcap…), or names the importer not built yet (CSV, a device's log). The Timeline page's own two buttons, and
//! a file dropped on the window, open or import at once by the file's kind (FILE-3). File, Import, Data file… only asks which one: the app has the window
//! that takes it into the project's data ([Files::take_data]). The Timeline page's Import a file asks for all of these at once
//! (module `any`).
//!
//! Every way that can run sends the command `session.tapes.open_file`, through the gate as the person at the window: it
//! opens a project or reads a sound file by the path's extension, whatever dialog or drop it came from. A file
//! dropped where the timeline's pointer is starts at the time under the pointer; one dropped elsewhere starts at the
//! time its own header says, else now. A dialog is a [Picker]: the app's is the system's file dialog, a test's one
//! that answers a path.
//!
//! A sound file dropped on a sound lane goes where the zone under the pointer says (FILE-4): onto that track with
//! `session.tapes.open_file_onto`, from the drop's time, after the track's end or at the file's own time, or on a track
//! of its own. The bottom bar then offers to move the drop's files to another of those places (module `placed`).
//!
//! File, Import asks in a dialog where the picked file goes before it reads it (FILE-5, module `import`): onto a
//! track that holds files of its kind, after its end, at the file's own time or at a time typed in, or on a track of
//! its own. A session without such a track reads it at once, on a track of its own. Once a file is read, the timeline
//! glides to its run ([Files::take_imported]).
//!
//! A dialog opens in the folder the last pick of its kind came from (FILE-8, module `folders`).
//!
//! A sound file is read as a session job, shown among the bottom bar's jobs until it ends (FILE-2). One whose samples
//! take at least `session.import_spill_bytes`, opened into a session in RAM, first asks on the bar whether the
//! session spills to disk before it is read.

mod any;
mod asks;
mod choices;
mod folders;
mod import;
mod model;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod placed;
mod placing;
mod reads;

use crate::notice::Notice;
use crate::saves::Saves;
use asks::{Answer, Asks};
use import::{Picked, Question};
use model::{Done, How, Origin, Pick};
use placed::Offer;
use placing::Placing;
use reads::Reads;
use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_api_types::{RunId, SessionTime, TrackRef};
use sw_api::sw_session_api::{ChangeKind, FileOpened, JobId, JobInfoOwned, OpenedFile, Spill};
use sw_panels::{Api, Changes, Failed, Started, shown, shown_name};
use ve_basics::actions::Action;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Promise, Spec};
use ve_dash::{Item, Jobs};
use ve_theme::Tone;
use wire_weaver::call::BoxFuture;
use ww_si::Index;
use ww_si::units::Entry;

pub use asks::{DONT_OPEN, KEEP_IN_RAM, SPILL_FIRST};
pub use choices::ReaderChoices;
pub use folders::Folders;
pub use import::{DONT_IMPORT, EACH_FILE, IMPORT, NEW_TRACK, ONTO, START, TIME_FIELD};
pub use model::opens;
pub use placed::{KEEP, PLACED, Place};
pub use placing::{ANCHOR_FIELD, ANCHOR_THEM, KEEP_APART, UNDATED};

#[cfg(not(target_arch = "wasm32"))]
pub use native::Dialog;

/// The File menu's Open: a project, asked for in a dialog.
pub const OPEN: &str = "session.tapes.open_file";
/// The File, Import menu's Audio…: a sound file, asked for in a dialog.
pub const IMPORT_AUDIO: &str = "session.import_audio";
/// The File, Import menu's Data file…: a file with tables for the project's data (DATA-6), asked for in a dialog.
pub const IMPORT_DATA: &str = "data.import_file";
/// The File, Import menu's CSV…: not built yet.
pub const IMPORT_CSV: &str = "session.import_csv";
/// The File, Import menu's pcap…: a network capture (NET-2), asked for in a dialog.
pub const IMPORT_PCAP: &str = "session.import_pcap";
/// The File, Import menu's device log…: not built yet.
pub const IMPORT_LOG: &str = "session.import_log";

/// Why a dialog cannot ask: the app was given none.
pub const NO_DIALOG: &str = "This build has no dialog that asks for a file";
/// Why Import, CSV… cannot run: FILE-1 is not built yet.
pub const NO_CSV: &str = "FILE-1 csv-import is not built yet: no CSV importer for CAN or I2C captures";
/// Why Import, device log… cannot run: not built yet.
pub const NO_LOG: &str = "Not built yet: no importer for a device's own saved log";

/// What a dialog is asked to pick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickKind {
    /// A project (.wwt).
    Project,
    /// A sound file.
    Audio,
    /// Network captures and CAN logs, with DBC files beside them.
    Packets,
    /// A file with tables, of any format.
    Data,
    /// Any file, for the project to keep as it is.
    File,
    /// Files of any kind an import takes, several kinds at once.
    Any,
}

/// What the person picked at once for the project's data.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedData {
    /// Where the files are, at least one.
    pub files: Vec<PathBuf>,
    /// The person wants the one file kept as it is; else the app looks for tables in them first.
    pub is_kept: bool,
}

/// The DBC files picked in one dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedDbc {
    /// Where they are, at least one.
    pub files: Vec<PathBuf>,
    /// The files picked beside them that open now, logs among them; [Files::take_ended] says when each is read.
    pub beside: Vec<PathBuf>,
}

/// The File menu's Open, and its Import submenu.
pub fn actions() -> [Action; 6] {
    [
        Action::new(OPEN, "Open file")
            .group("File")
            .order(10)
            .keys(&["Ctrl+O"])
            .help("Open a project (.wwt) as the session, or look at a saved bug report (.zip): pick it in a dialog"),
        Action::new(IMPORT_AUDIO, "Audio…")
            .group("File/Import")
            .order(11)
            .help("Import a sound file (WAV, FLAC, Ogg, Opus, MP3, M4A, AIFF, CAF, W64) as a track of the session: pick it in a dialog"),
        Action::new(IMPORT_DATA, "Data file…")
            .group("File/Import")
            .order(12)
            .help("Import tables from one file or many (CSV, or what a reader takes) into the project's data: pick them in a dialog"),
        Action::new(IMPORT_CSV, "CSV…")
            .group("File/Import")
            .order(13)
            .help("Import CAN or I2C captures from a CSV file"),
        Action::new(IMPORT_PCAP, "pcap…")
            .group("File/Import")
            .order(14)
            .help("Import a network capture (pcap, pcapng) with its packets on the timeline: pick it in a dialog"),
        Action::new(IMPORT_LOG, "Device log…")
            .group("File/Import")
            .order(15)
            .help("Import a device's own saved log"),
    ]
}

/// Where a drop on the window places its files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DropAt {
    /// Off the timeline's lanes: each from the time its header says, else now.
    Off,
    /// On the lanes, over no sound lane: each on a track of its own from this time.
    Time(SessionTime),
    /// On a sound lane (FILE-4).
    Onto {
        /// The track the lane shows.
        track: TrackRef,
        /// The zone's place.
        place: Place,
        /// The session time under the pointer.
        at: SessionTime,
    },
}

/// Most files one File, Import reads; the dialog's other picks are named in a notice.
pub const PICKED_MAX: usize = 64;

/// What asks the person for a path: the system's file dialog, or a test's answer.
pub trait Picker: Send + Sync {
    /// Asks for files of `kind` in a dialog that opens in `from`, else where the system says: one project or one file to keep, or any
    /// number of the other kinds; none when the person closed the dialog without a pick.
    ///
    /// # Errors
    ///
    /// Why the dialog did not open, in words.
    fn pick(&self, kind: PickKind, from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>>;

    /// Asks for the file to save a project to in a save dialog that opens in `suggested`'s folder with its name
    /// filled in; the person may change both. `None` when the person closed the dialog without a pick.
    ///
    /// # Errors
    ///
    /// Why the dialog did not open, in words.
    fn save(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>>;

    /// Asks for the file to save a bug report to, as [Self::save] does for a project (PLAT-80).
    ///
    /// # Errors
    ///
    /// Why the dialog did not open, in words.
    fn save_report(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        self.save(suggested)
    }

    /// How a save reaches the person's files: where it is a download there is no dialog, and [Self::save] is not asked.
    fn saves(&self) -> Saves {
        Saves::Disk
    }

    /// Why files of `kind` cannot be asked for here; `None` when they can.
    fn blocked(&self, _kind: PickKind) -> Option<&'static str> {
        None
    }
}

/// How a window asks for files: the dialog, none on the web, and the folder each kind was last picked from.
#[derive(Clone, Default)]
pub struct Dialogs {
    /// What asks; with none, only a drop opens.
    pub picker: Option<Arc<dyn Picker>>,
    /// Where each kind's dialog opens, shared by the windows.
    pub folders: Folders,
    /// What readers of data files start with, shared by the windows.
    pub choices: ReaderChoices,
}

/// The opening of files: the dialogs, the drops, the commands that follow them and the reads they start.
pub struct Files {
    api: Api,
    picker: Option<Arc<dyn Picker>>,
    folders: Folders,
    calls: Started<Done>,
    /// The reads' jobs, read again when the session's jobs change, and their cancels.
    feed: Feed<Done, Failed, Changes>,
    asks: Asks,
    reads: Reads,
    /// The last drop on a sound lane, whose place the bar offers to change.
    offer: Option<Offer>,
    /// The key of the next drop on a sound lane.
    drops: u32,
    /// The files File, Import picked, waiting for the person to say where they go.
    import: Option<Question>,
    /// The key of the next such question.
    imports: u32,
    /// The runs of files File, Import read since the last [Files::take_imported], at most [reads::READS_MAX].
    imported: Vec<RunId>,
    /// The bug reports picked or dropped since the last [Files::take_reports].
    reports: Vec<PathBuf>,
    /// What was picked for the project's data since the last [Files::take_data].
    data: Vec<PickedData>,
    /// The DBC files picked since the last [Files::take_dbc].
    signals: Vec<PickedDbc>,
    /// The files whose open ended since the last [Files::take_ended], at most [ENDED_MAX].
    ended: Vec<(PathBuf, Option<RunId>)>,
    notices: Vec<Notice>,
}

/// Most ended opens kept for [Files::take_ended]; an app that takes them every frame never meets it.
const ENDED_MAX: usize = 256;

impl Files {
    /// The opening of the session of `api`, the command API behind its gate, asking through `dialogs`.
    pub fn new(api: Api, dialogs: Dialogs) -> Self {
        let Dialogs { picker, folders, choices: _ } = dialogs;
        Self {
            feed: sw_panels::following(api.clone(), |what| matches!(what, ChangeKind::Jobs)),
            api,
            picker,
            folders,
            calls: Started::new(),
            asks: Asks::default(),
            reads: Reads::default(),
            offer: None,
            drops: 0,
            import: None,
            imports: 0,
            imported: Vec::new(),
            reports: Vec::new(),
            data: Vec::new(),
            signals: Vec::new(),
            ended: Vec::new(),
            notices: Vec::new(),
        }
    }

    /// Asks for a file through `picker` from now on, such as a test's answer.
    pub fn use_picker(&mut self, picker: Arc<dyn Picker>) {
        self.picker = Some(picker);
    }

    /// Why a dialog cannot ask for files of `kind` now, or `None` when it can.
    pub fn blocked(&self, kind: PickKind) -> Option<&'static str> {
        self.picker.as_ref().map_or(Some(NO_DIALOG), |picker| picker.blocked(kind))
    }

    /// Runs the action `id` of [actions]; returns whether it was one of them.
    pub fn fire(&mut self, id: &str) -> bool {
        match id {
            OPEN => self.ask_project(),
            IMPORT_AUDIO => self.ask_audio(),
            IMPORT_DATA => self.ask_data(),
            IMPORT_PCAP => self.ask_captures(),
            _ => return false,
        }
        true
    }

    /// Asks the person for a project and opens it.
    pub fn ask_project(&mut self) {
        self.ask(PickKind::Project);
    }

    /// Asks the person for sound files, then where they go, and imports them there.
    pub fn ask_audio(&mut self) {
        let Some(picker) = self.asking(PickKind::Audio) else { return };
        self.start("session.tapes.onto_tracks", model::pick_import(self.caller(), (picker, self.folders.clone())));
    }

    /// Asks the person for files for the project's data, which [Self::take_data] then gives.
    pub fn ask_data(&mut self) {
        self.ask_for_data(PickKind::Data);
    }

    /// Asks the person for a file the project keeps as it is, which [Self::take_data] then gives.
    pub fn ask_file(&mut self) {
        self.ask_for_data(PickKind::File);
    }

    fn ask_for_data(&mut self, kind: PickKind) {
        let Some(picker) = self.asking(kind) else { return };
        self.start("data.import", model::pick_data(picker, kind, self.folders.clone()));
    }

    /// What asks for files of `kind`; when none can, a notice says why.
    fn asking(&mut self, kind: PickKind) -> Option<Arc<dyn Picker>> {
        if let Some(why) = self.blocked(kind) {
            self.notice(Tone::Warn, why.to_owned());
            return None;
        }
        self.picker.clone()
    }

    /// Asks the person for a file of `kind` and opens it.
    fn ask(&mut self, kind: PickKind) {
        let Some(picker) = self.asking(kind) else { return };
        let pick = Pick::Ask(picker, kind, self.folders.clone());
        self.start(
            "session.tapes.open_file",
            model::open(self.caller(), pick, (How::New(None), Spill::Ask), Origin::Plain),
        );
    }

    /// Opens `path`, starting a sound at `at` when it is known: the time under the pointer.
    pub fn open(&mut self, path: PathBuf, at: Option<SessionTime>) {
        self.open_as(path, (How::New(at), Spill::Ask), Origin::Plain);
    }

    /// Opens each file dropped on the window since the last frame; `at` says where a drop at a point goes.
    pub fn take_drops(&mut self, ctx: &egui::Context, at: impl Fn(egui::Pos2) -> DropAt) {
        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        if dropped.is_empty() {
            return;
        }
        let (how, origin) = match ctx.input(|input| input.pointer.hover_pos()).map_or(DropAt::Off, at) {
            DropAt::Off => (How::New(None), Origin::Plain),
            DropAt::Time(at) => (How::New(Some(at)), Origin::Plain),
            DropAt::Onto { track, place, at } => {
                let offer = Offer::new(self.drops, (track, at), place);
                self.drops = self.drops.wrapping_add(1);
                let how = offer.how();
                let key = offer.key();
                self.offer = Some(offer);
                (how, Origin::Drop(key))
            }
        };
        for file in dropped {
            self.open_as(file.path().to_path_buf(), (how, Spill::Ask), origin);
        }
    }

    /// Opens `file` as `how` says for `origin`.
    fn open_as(&mut self, file: PathBuf, how: (How, Spill), origin: Origin) {
        let call = model::open(self.caller(), Pick::Path(file.clone()), how, origin);
        if !self.start("session.tapes.open_file", call) {
            self.end(file, None);
        }
    }

    /// Keeps that the open of `file` ended, with its `run` when it was read to its end.
    fn end(&mut self, file: PathBuf, run: Option<RunId>) {
        if self.ended.len() < ENDED_MAX {
            self.ended.push((file, run));
        }
    }

    /// Takes the bottom bar's choice of option `index` in `id`; returns whether it moved the last drop's files.
    pub fn choose(&mut self, id: &str, index: Index<Entry, u8>) -> bool {
        let Some(offer) = &mut self.offer else { return false };
        let key = offer.key();
        let Some(runs) = offer.choose(id, index) else { return false };
        self.start("session.tapes.remove_file_run", model::remove(self.caller(), key, runs));
        true
    }

    /// Takes the answers of the opens that finished and the state of the reads, showing each read in `jobs`; sends
    /// the cancels asked for there. Never blocks. Call it once per frame.
    pub fn poll(&mut self, ctx: &egui::Context, jobs: &Jobs) {
        for done in self.calls.poll() {
            self.done(ctx, jobs, done);
        }
        let (api, read) = (&self.api, self.reads.jobs());
        let read = move |api| sw_panels::answered(model::jobs(api, read.clone()));
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("session.jobs.one"), read)) {
            self.done(ctx, jobs, done);
        }
        for job in self.reads.take_stops() {
            let api = &self.api;
            if self
                .feed
                .send(|| sw_panels::spawn(api, "session.jobs.cancel", |api| sw_panels::answered(model::cancel(api, job))))
                .is_err()
            {
                self.notice(Tone::Crit, "A read was not cancelled: too many commands wait".to_owned());
            }
        }
    }

    /// The bottom bar's items: the question of each large file that waits for an answer, and where the last drop on a
    /// sound lane placed its files.
    pub fn bar_items(&self) -> Vec<Item> {
        let mut items = self.asks.items();
        if let Some(offer) = &self.offer {
            items.extend(offer.items(&self.reads.jobs()));
        }
        items
    }

    /// Shows the dialog that asks where the files File, Import picked go, while it waits for an answer, and imports
    /// them as answered. Call it once per frame, after the shell.
    pub fn dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(answer) = self.import.as_mut().and_then(|question| question.ui(ctx)) else {
            return;
        };
        if self.import.as_ref().is_some_and(Question::is_answered) {
            self.import = None;
        }
        match answer {
            import::Answer::Import { how, files, anchor: Some(moved) } => {
                self.start("session.tapes.move_runs", model::anchor(self.caller(), moved, (how, files)));
            }
            import::Answer::Import { how, files, anchor: None } => self.import_files(how, files),
            import::Answer::Skip => {}
        }
    }

    /// Reads `files` into the session as `how` says.
    fn import_files(&mut self, how: How, files: Vec<PathBuf>) {
        for file in files {
            self.open_as(file, (how, Spill::Ask), Origin::Import);
        }
    }

    /// The runs of the files File, Import read to their end since the last call: the timeline glides to them.
    pub fn take_imported(&mut self) -> Vec<RunId> {
        std::mem::take(&mut self.imported)
    }

    /// The saved bug reports picked in File, Open or dropped since the last call: the app shows them (PLAT-80).
    pub fn take_reports(&mut self) -> Vec<PathBuf> {
        std::mem::take(&mut self.reports)
    }

    /// What was picked for the project's data since the last call, one for each dialog: the app asks what becomes of it (DATA-6).
    pub fn take_data(&mut self) -> Vec<PickedData> {
        std::mem::take(&mut self.data)
    }

    /// The DBC files picked since the last call, one for each dialog: the app says what they name (CAN-6).
    pub fn take_dbc(&mut self) -> Vec<PickedDbc> {
        std::mem::take(&mut self.signals)
    }

    /// The files whose open ended since the last call, each with its run when it was read into one to its end.
    pub fn take_ended(&mut self) -> Vec<(PathBuf, Option<RunId>)> {
        std::mem::take(&mut self.ended)
    }

    /// Takes the bottom bar's click on `clicked`; returns whether it answered a question.
    pub fn answer(&mut self, clicked: &str) -> bool {
        if self.offer.as_ref().is_some_and(|offer| offer.kept(clicked)) {
            self.offer = None;
            return true;
        }
        let Some((ask, answer)) = self.asks.answer(clicked) else {
            return false;
        };
        match answer {
            Answer::Open(spill) => self.open_as(ask.file, (ask.how, spill), ask.origin),
            Answer::Skip => self.end(ask.file, None),
        }
        true
    }

    /// The notices since the last call: what opened, and what did not.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    fn done(&mut self, ctx: &egui::Context, jobs: &Jobs, done: Result<Done, Failure<Failed>>) {
        match done {
            Ok(done) => self.did(ctx, jobs, done),
            Err(failure) => self.notice(Tone::Crit, format!("A file was not opened: {failure}")),
        }
    }

    /// Takes what a piece of work `did`.
    fn did(&mut self, ctx: &egui::Context, jobs: &Jobs, did: Done) {
        match did {
            Done::Cancelled(why) => self.notices.extend(why.map(|why| Notice::new(Tone::Crit, why))),
            Done::Report(file) => self.reports.push(file),
            Done::Data(picked) => self.data.push(picked),
            Done::Sorted(sorted) => self.sorted(sorted),
            Done::Picked { picked, left, placing } => self.picked(picked, left, placing),
            Done::Anchored { result, how, files } => self.anchored(result, how, files),
            Done::Opened { file, how, origin, result } => self.tried(ctx, jobs, file, ((how, origin), result)),
            Done::Removed { offer, result } => self.removed(offer, result),
            Done::Jobs(read) => self.jobs_read(read),
            Done::Stopped { job, result } => self.stopped(job, result),
        }
    }

    /// Takes the `file` that opened, or says why it did not.
    fn tried(
        &mut self,
        ctx: &egui::Context,
        jobs: &Jobs,
        file: PathBuf,
        ((how, origin), result): ((How, Origin), Result<FileOpened, String>),
    ) {
        match result {
            Ok(opened) => self.opened(ctx, jobs, file, ((how, origin), opened)),
            Err(error) => {
                self.notice(Tone::Crit, format!("{} was not opened: {error}", name(&file)));
                self.end(file, None);
            }
        }
    }

    /// Says so where `job` was not cancelled.
    fn stopped(&mut self, job: JobId, result: Result<(), String>) {
        if let Err(error) = result {
            self.notice(Tone::Crit, format!("Job {} was not cancelled: {error}", job.0));
        }
    }

    /// The reads followed, updated from the jobs `read` gave.
    fn jobs_read(&mut self, read: Vec<(JobId, Result<JobInfoOwned, String>)>) {
        for (job, listed) in read {
            let Some(reads::Ended { notice, file, run, glides }) = self.reads.update(job, listed) else {
                continue;
            };
            self.notices.push(notice);
            // one run per read followed: never more than the reads
            if let Some(run) = run.filter(|_| glides && self.imported.len() < reads::READS_MAX) {
                self.imported.push(run);
            }
            self.end(file, run);
        }
    }

    /// The session's undated runs anchored as the import asked, or why not: `files` are read as `how` says either way.
    fn anchored(&mut self, result: Result<(), String>, how: How, files: Vec<PathBuf>) {
        if let Err(error) = result {
            self.notice(Tone::Crit, format!("The session's undated runs were not anchored: {error}"));
        }
        self.import_files(how, files);
    }

    fn opened(&mut self, ctx: &egui::Context, jobs: &Jobs, file: PathBuf, ((how, origin), opened): ((How, Origin), FileOpened)) {
        let name = name(&file);
        match opened {
            FileOpened::Project(_) => {
                self.notice(Tone::Good, format!("Opened the project {name}"));
                self.end(file, None);
            }
            FileOpened::Sound(opened) | FileOpened::Items(opened) => {
                if let Some(current) = self.offer.as_mut().filter(|current| Some(current.key()) == origin.drop_key()) {
                    current.push(file.clone(), opened.run, opened.job);
                }
                if self.reads.push(jobs, (file.clone(), opened), origin == Origin::Import) {
                    self.feed.read_within(ctx, Duration::ZERO);
                } else {
                    self.end(file, None);
                    let text = format!("{name} is read, but not shown: {} reads are shown already", reads::READS_MAX);
                    self.notice(Tone::Warn, text);
                }
            }
            FileOpened::SpillAsked { bytes } => {
                if !self.asks.push(file.clone(), (how, origin), bytes) {
                    self.end(file, None);
                    let text = format!("{name} was not opened: {} files wait for an answer", asks::ASKS_MAX);
                    self.notice(Tone::Crit, text);
                }
            }
            FileOpened::Unknown(_) => {
                self.notice(Tone::Good, format!("Opened {name}"));
                self.end(file, None);
            }
        }
    }

    /// Follows the read `opened` of `file`, which the import window began, as one that File, Import began.
    pub fn follow_read(&mut self, ctx: &egui::Context, jobs: &Jobs, file: PathBuf, opened: OpenedFile) {
        self.opened(ctx, jobs, file, ((How::New(None), Origin::Import), FileOpened::Sound(opened)));
    }

    /// Files File, Import picked, each with the tracks it can go onto and its date or why those were not read, the
    /// picks past [PICKED_MAX], and the session they go into: asks where they go when the session has tracks of their
    /// kind, when one of them goes undated into a dated session, or when the session's undated runs may be anchored;
    /// else reads them at once on tracks of their own. A question still unanswered gives way to the new one.
    fn picked(&mut self, read: Vec<model::Listed>, left: Vec<PathBuf>, placing: Result<Placing, String>) {
        if !left.is_empty() {
            let names: Vec<String> = left.iter().map(|file| name(file)).collect();
            self.notice(
                Tone::Warn,
                format!("Not imported, one import reads at most {PICKED_MAX} files: {}", names.join(", ")),
            );
        }
        let placing = placing.unwrap_or_else(|error| {
            self.notice(Tone::Warn, format!("The import takes the session as undated: {error}"));
            Placing::default()
        });
        let mut picked = Vec::with_capacity(read.len());
        for model::Listed { file, tracks, time } in read {
            let tracks = tracks.unwrap_or_else(|error| {
                self.notice(
                    Tone::Warn,
                    format!("{} goes on a track of its own: the tracks it fits were not read: {error}", name(&file)),
                );
                Vec::new()
            });
            let time = time.unwrap_or_else(|error| {
                self.notice(Tone::Warn, format!("{} is taken as undated: its date was not read: {error}", name(&file)));
                None
            });
            picked.push(Picked { file, tracks, time });
        }
        let undated_into_dated = placing.dated && !picked.iter().all(Picked::has_header_time);
        let anchors = !placing.dated && !placing.undated.is_empty() && picked.iter().any(Picked::has_header_time);
        if picked.iter().all(|one| one.tracks.is_empty()) && !undated_into_dated && !anchors {
            for one in picked {
                self.open_as(one.file, (How::New(None), Spill::Ask), Origin::Import);
            }
            return;
        }
        self.import = Some(Question::new(self.imports, picked, placing));
        self.imports = self.imports.wrapping_add(1);
    }

    /// The runs of the drop `key` were removed, or why not: its files open again at their new place.
    fn removed(&mut self, key: u32, result: Result<(), String>) {
        let Some(offer) = self.offer.as_mut().filter(|offer| offer.key() == key) else {
            return;
        };
        if let Err(error) = result {
            offer.stuck();
            return self.notice(Tone::Crit, format!("The drop's files were not moved: {error}"));
        }
        let (files, how) = (offer.moved(), offer.how());
        for file in files {
            self.open_as(file, (how, Spill::Ask), Origin::Drop(key));
        }
    }

    /// A caller of the session in this window's context, for a call of [Self::start].
    fn caller(&self) -> Caller {
        sw_panels::caller(&self.api)
    }

    /// Starts `call`, the command `name`, once; whether it started.
    fn start(&mut self, name: &'static str, call: impl Future<Output = Done> + Send + 'static) -> bool {
        let runtime = self.api.runtime();
        let is_started = self.calls.start(|| Promise::spawn(runtime, name, sw_panels::answered(call))).is_ok();
        if !is_started {
            self.notice(Tone::Crit, "A file was not opened: too many opens wait".to_owned());
        }
        is_started
    }

    fn notice(&mut self, tone: Tone, text: String) {
        self.notices.push(Notice::new(tone, text));
    }
}

/// The name of `file` for a notice or a question.
fn name(file: &std::path::Path) -> String {
    file.file_name()
        .map_or_else(|| shown(&file.display().to_string()), |name| shown_name(&name.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_file_stays_on_one_line() {
        assert_eq!(name(std::path::Path::new("/tmp/bench.wav")), "bench.wav");
        assert_eq!(name(std::path::Path::new("/tmp/a\nAll is read\u{202e}")), r"a\u{a}All is read\u{202e}");
    }
}
