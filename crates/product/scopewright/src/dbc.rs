//! The DBC files dropped on a window or picked in its dialogs (CAN-6). One dropped on a lane of CAN frames opens the CAN panel
//! there, which brings it into the project. One that came together with a log waits until the log is read; the bottom bar then
//! asks which of its buses it names. Any other is brought into the project, and a notice says where it is used.

use crate::pages::Page;
use crate::window::Window;
use eframe::egui;
use std::path::{Path, PathBuf};
use sw_api::sw_api_types::{RunId, SessionId, TrackRef};
use sw_can_ui::{Brought, RecordedBus};
use sw_capture::Captures;
use sw_panels::{Api, Started};
use sw_session_ui::{Notice, PickedDbc};
use ve_dash::Item;
use ve_theme::Tone;

/// Most files that wait for their logs, and most questions; the oldest goes first, with a notice.
const WAITING_MAX: usize = 16;
/// The start of the ids of the questions' bar items.
const PREFIX: &str = "can.dbc.";
/// The end of the id of the button that declines.
const NO: &str = "no";
/// Where a file in the project is used.
const USED: &str = "The menu of a lane of CAN frames puts its signals on the timeline: Signals of a DBC file\u{2026}";

/// What a call of a file gave.
enum Done {
    /// The file was brought into the project, or not.
    Brought(PathBuf, Result<Brought, String>),
    /// The panel of the track is there to bring the file in, or not.
    Shown(TrackRef, PathBuf, Result<(), String>),
}

/// A file that waits for the files it came with.
struct Waiting {
    session: SessionId,
    file: PathBuf,
    /// Those that are still read.
    beside: Vec<PathBuf>,
    /// Those that were read, with their runs, until the session is in front.
    read: Vec<(PathBuf, RunId)>,
    /// A log among them had CAN frames.
    is_asked: bool,
}

/// The question which buses of a log a file names.
struct Question {
    key: u32,
    session: SessionId,
    file: PathBuf,
    log: String,
    /// The buses it was not used on yet, at least one.
    buses: Vec<RecordedBus>,
}

/// The DBC files on their way into the projects of a window.
pub(crate) struct DbcFiles {
    api: Api,
    calls: Started<Done>,
    waiting: Vec<Waiting>,
    questions: Vec<Question>,
    /// The key of the next question.
    next: u32,
    notices: Vec<Notice>,
}

impl DbcFiles {
    /// The files of a window whose panels call through `api`.
    pub(crate) fn new(api: Api) -> Self {
        Self {
            api,
            calls: Started::new(),
            waiting: Vec::new(),
            questions: Vec::new(),
            next: 0,
            notices: Vec::new(),
        }
    }

    /// Takes the files `picked` together in `session`: they wait for the files beside them, else go to the `lane` they were
    /// dropped on, else into the project.
    fn take(&mut self, session: SessionId, picked: PickedDbc, lane: Option<TrackRef>) {
        let PickedDbc { files, beside } = picked;
        let mut lane = lane.filter(|_| beside.is_empty());
        for file in files {
            if !beside.is_empty() {
                self.wait(Waiting {
                    session,
                    file,
                    beside: beside.clone(),
                    read: Vec::new(),
                    is_asked: false,
                });
            } else if let Some(track) = lane.take() {
                // a track takes its names from one file
                self.show(track, file);
            } else {
                self.bring(file);
            }
        }
    }

    fn wait(&mut self, waiting: Waiting) {
        if self.waiting.len() >= WAITING_MAX {
            let oldest = self.waiting.remove(0);
            self.gave_way(&oldest.file);
        }
        self.waiting.push(waiting);
    }

    fn gave_way(&mut self, file: &Path) {
        let text = format!("{} was not brought in: more than {WAITING_MAX} DBC files wait", name(file));
        self.notices.push(Notice::new(Tone::Warn, text));
    }

    /// Takes that the open of `file` ended, with its `run` when it was read.
    fn ended(&mut self, file: &Path, run: Option<RunId>) {
        for waiting in &mut self.waiting {
            let Some(at) = waiting.beside.iter().position(|beside| beside == file) else {
                continue;
            };
            let file = waiting.beside.remove(at);
            waiting.read.extend(run.map(|run| (file, run)));
        }
    }

    /// Asks about the logs read in `session`, whose store is that of `captures`, and brings in the files whose logs had no CAN
    /// frames.
    fn follow(&mut self, session: SessionId, captures: &Captures) {
        for mut waiting in std::mem::take(&mut self.waiting) {
            if waiting.session != session {
                self.waiting.push(waiting);
                continue;
            }
            for (log, run) in std::mem::take(&mut waiting.read) {
                waiting.is_asked |= self.ask((session, &waiting.file), &log, sw_can_ui::buses_of(captures, run));
            }
            if !waiting.beside.is_empty() {
                self.waiting.push(waiting);
            } else if !waiting.is_asked {
                self.bring(waiting.file);
            }
        }
    }

    /// Asks which of `buses` of `log` the file names; whether there is one.
    fn ask(&mut self, (session, file): (SessionId, &Path), log: &Path, buses: Result<Vec<RecordedBus>, String>) -> bool {
        let buses = buses.unwrap_or_else(|why| {
            let text = format!("The buses of {} were not read: {why}", name(log));
            self.notices.push(Notice::new(Tone::Warn, text));
            Vec::new()
        });
        if buses.is_empty() {
            return false;
        }
        if self.questions.len() >= WAITING_MAX {
            let oldest = self.questions.remove(0);
            self.gave_way(&oldest.file);
        }
        self.questions.push(Question {
            key: self.next,
            session,
            file: file.to_path_buf(),
            log: name(log),
            buses,
        });
        self.next = self.next.wrapping_add(1);
        true
    }

    /// The bottom bar's items of the questions of `session`.
    pub(crate) fn bar_items(&self, session: SessionId) -> Vec<Item> {
        let asked = self.questions.iter().filter(|question| question.session == session);
        asked.flat_map(items).collect()
    }

    /// Takes the bottom bar's click on `clicked`, when it answers a question.
    pub(crate) fn answer(&mut self, clicked: &str) {
        let Some((key, answer)) = clicked.strip_prefix(PREFIX).and_then(|id| id.split_once('.')) else {
            return;
        };
        let Some(at) = self.questions.iter().position(|question| key.parse() == Ok(question.key)) else {
            return;
        };
        if answer == NO {
            self.questions.remove(at);
            return;
        }
        let Some(question) = self.questions.get_mut(at) else { return };
        let bus = question.buses.iter().position(|bus| answer.parse() == Ok(bus.track.track.0));
        let Some(bus) = bus.map(|bus| question.buses.remove(bus)) else {
            return;
        };
        let (file, is_answered) = (question.file.clone(), question.buses.is_empty());
        if is_answered {
            self.questions.remove(at);
        }
        self.show(bus.track, file);
    }

    /// Opens the CAN panel of `track`, which then brings in `file`.
    fn show(&mut self, track: TrackRef, file: PathBuf) {
        let shown = file.clone();
        let call = |api: sw_api::Caller| async move {
            let result = sw_can_ui::show_on(&api, track).await;
            Ok(Done::Shown(track, shown, result))
        };
        let started = self.calls.start(|| sw_panels::spawn(&self.api, "layouts.open_widget", call)).is_ok();
        self.refused(started, &file);
    }

    /// Copies `file` into the project.
    fn bring(&mut self, file: PathBuf) {
        let from = file.clone();
        let call = |api: sw_api::Caller| async move {
            let result = sw_can_ui::bring(api, from.clone(), false).await;
            Ok(Done::Brought(from, result))
        };
        let started = self.calls.start(|| sw_panels::spawn(&self.api, "can.dbc", call)).is_ok();
        self.refused(started, &file);
    }

    fn refused(&mut self, is_started: bool, file: &Path) {
        if !is_started {
            let text = format!("{} was not brought in: too many commands wait", name(file));
            self.notices.push(Notice::new(Tone::Crit, text));
        }
    }

    /// Takes the answers of the calls; gives what the person is told. Never blocks. Call it once per frame.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Vec<Notice> {
        for done in self.calls.poll() {
            let notice = match done {
                Ok(Done::Brought(file, result)) => Some(brought(&name(&file), result)),
                Ok(Done::Shown(track, file, Ok(()))) => {
                    sw_can_ui::bring_into(ctx, track, file);
                    None
                }
                Ok(Done::Shown(_, file, Err(why))) => {
                    let text = format!("{} was not brought in, the CAN panel did not open: {why}", name(&file));
                    Some(Notice::new(Tone::Crit, text))
                }
                Err(failure) => Some(Notice::new(Tone::Crit, format!("A DBC file was not brought in: {failure}"))),
            };
            self.notices.extend(notice);
        }
        std::mem::take(&mut self.notices)
    }
}

/// What the person is told once `file` was brought in, or not.
fn brought(file: &str, result: Result<Brought, String>) -> Notice {
    match result {
        Ok(Brought::At(path)) => Notice::new(Tone::Good, format!("{file} is in the project as {path}. {USED}")),
        Ok(Brought::Taken(_, path)) => Notice::new(
            Tone::Warn,
            format!("{file} was not brought in: another file is {path}. Drop it on a lane of CAN frames to replace that one"),
        ),
        // only a dialog closed without a pick brings nothing
        Ok(Brought::Nothing) => Notice::new(Tone::Warn, format!("{file} was not brought in")),
        Err(why) => Notice::new(Tone::Crit, format!("{file} was not brought in: {why}")),
    }
}

/// The items of `question`: what it asks, a button for each bus, and the one that declines.
fn items(question: &Question) -> Vec<Item> {
    let Question { key, file, log, buses, .. } = question;
    let file = name(file);
    let id = |answer: &str| format!("{PREFIX}{key}.{answer}");
    let text = match buses.as_slice() {
        [bus] if !bus.name.is_empty() => format!("Use {file} on {} of {log}?", bus.name),
        [_] => format!("Use {file} on {log}?"),
        _ => format!("Use {file} on a bus of {log}?"),
    };
    let asked = Item::text(text).id(id("file")).tone(Tone::Accent);
    let mut items = vec![asked.hover(format!("{file} came together with {log}: it can name the signals in the frames of the log"))];
    items.extend(buses.iter().map(|bus| {
        let label = match buses.as_slice() {
            [_] => "Use it".to_owned(),
            _ if bus.name.is_empty() => "Bus without a name".to_owned(),
            _ => bus.name.clone(),
        };
        Item::button(id(&bus.track.track.0.to_string()), label).hover(format!(
            "Brings {file} into the project and opens the CAN panel on these frames, where each signal gets a lane by a tick"
        ))
    }));
    items.push(Item::button(id(NO), "Not now").hover(format!("Leaves {file} out of the project")));
    items
}

/// The name of `file` for a notice or a button.
fn name(file: &Path) -> String {
    let name = file.file_name().unwrap_or(file.as_os_str());
    sw_panels::shown_name(&name.to_string_lossy())
}

impl Window {
    /// Takes the DBC files out of what was dropped on the window; the rest stays for [Self::take_drops].
    pub(crate) fn take_dbc_drops(&mut self, ctx: &egui::Context) {
        let is_dropped = |input: &egui::InputState| input.raw.dropped_files.iter().any(|file| sw_can_ui::is_dbc(file.path()));
        if !ctx.input(is_dropped) {
            return;
        }
        let dropped = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        let (signals, others): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|file| sw_can_ui::is_dbc(file.path()));
        // a file for the import window opens nothing that a DBC file could wait for
        let is_data = self.page() == Page::Data;
        let opens = others.iter().filter(|file| {
            if is_data {
                self.files.opens(file.path())
            } else {
                !self.files.is_for_window(file.path())
            }
        });
        let picked = PickedDbc {
            files: signals.iter().map(|file| file.path().to_path_buf()).collect(),
            beside: opens.map(|file| file.path().to_path_buf()).collect(),
        };
        ctx.input_mut(|input| input.raw.dropped_files = others);
        let pos = ctx.input(|input| input.pointer.hover_pos()).filter(|_| !is_data);
        let lane = pos.and_then(|pos| sw_timeline_ui::frames_at(ctx, pos));
        self.dbc.take(self.commands.focused(), picked, lane);
    }

    /// Follows the DBC files picked in a dialog and the logs that were read beside one.
    pub(crate) fn follow_dbc(&mut self, ctx: &egui::Context) {
        let session = self.commands.focused();
        for picked in self.files.take_dbc() {
            self.dbc.take(session, picked, None);
        }
        for (file, run) in self.files.take_ended() {
            self.dbc.ended(&file, run);
        }
        self.dbc.follow(session, &self.commands.captures());
        let notices = self.dbc.poll(ctx);
        self.tell(notices);
    }
}
