//! What the project keeps of the bus, its file read and written, and the saved frames in it (CAN-7).
//!
//! Another window or an agent may change the file at any time, and a write replaces it whole. So the file is read again
//! when the project's data changed, and before each write: a write puts the changes asked for here into the file as it is
//! then.

use crate::draft::Draft;
use crate::request;
use crate::sections::section;
use crate::send::name;
use crate::signals::{self, Naming};
use egui::{Button, Context, RichText, Role, TextEdit, Ui};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_session_api::ChangeKind;
use sw_can::bench::{BusFile, BusFileError, FILE_MAX, FRAMES_MAX, LANES_MAX, SavedFrame};
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Spec};
use ve_theme::{Tip, Tone, props};

/// Width of the field of a frame's name, in points.
const NAME_WIDTH: f32 = 120.0;
/// Longest name of a saved frame, in characters.
const NAME_MAX: usize = 64;
/// Most changes that wait for a write.
const EDITS_MAX: usize = 256;

/// A change of the bus's file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Edit {
    /// A frame more, at the end.
    Add(SavedFrame),
    /// The frame that stood at a place gets a name.
    Rename(Stood, String),
    /// The frame that stood at a place goes.
    Remove(Stood),
    /// A frame that was removed comes back to its place.
    PutBack(Stood),
    /// The signals are named by the DBC file at this path.
    Dbc(String),
    /// A signal gets a lane of its own, or has none any more.
    Lane(String, bool),
    /// No signal has a lane.
    NoLanes,
}

/// A saved frame and the place it was seen at, from 0. Another writer may have moved it since.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Stood {
    at: usize,
    frame: SavedFrame,
}

impl Stood {
    /// Where it stands in `frames` now.
    fn find(&self, frames: &[SavedFrame]) -> Result<usize, String> {
        if frames.get(self.at) == Some(&self.frame) {
            return Ok(self.at);
        }
        let found = frames.iter().position(|frame| *frame == self.frame);
        found.ok_or_else(|| format!("another window or an agent changed the saved frame {} meanwhile", called(&self.frame)))
    }

    /// Names it `name` where it stands in `frames` now.
    fn rename(&self, name: String, frames: &mut [SavedFrame]) -> Result<(), String> {
        let at = self.find(frames)?;
        if let Some(frame) = frames.get_mut(at) {
            frame.name = name;
        }
        Ok(())
    }

    /// Takes it out of `frames`, where it stands in them now.
    fn remove(&self, frames: &mut Vec<SavedFrame>) -> Result<(), String> {
        let at = self.find(frames)?;
        drop(frames.remove(at));
        Ok(())
    }
}

impl Edit {
    /// Makes the change in `file`.
    ///
    /// # Errors
    ///
    /// Why it cannot be made there, for the person; the file is as it was.
    fn apply(self, file: &mut BusFile) -> Result<(), String> {
        match self {
            Self::Add(frame) => {
                let at = file.frames.len();
                insert(file, Stood { at, frame }, "saved")
            }
            Self::Rename(stood, name) => stood.rename(name, &mut file.frames),
            Self::Remove(stood) => stood.remove(&mut file.frames),
            Self::PutBack(stood) => insert(file, stood, "put back"),
            Self::Dbc(path) => {
                file.dbc = Some(path);
                Ok(())
            }
            Self::Lane(lane, is_on) => set_lane(file, lane, is_on),
            Self::NoLanes => {
                file.lanes.clear();
                Ok(())
            }
        }
    }
}

/// Puts the frame of `stood` into `file` at its place, or at the end of a shorter list. `done` is what a full file says was
/// not done with it: "saved".
fn insert(file: &mut BusFile, stood: Stood, done: &str) -> Result<(), String> {
    if is_full(file) {
        return Err(format!("{} was not {done}: {}", called(&stood.frame), full()));
    }
    file.frames.insert(stood.at.min(file.frames.len()), stood.frame);
    Ok(())
}

/// Gives the signal `lane` a lane of its own in `file`, or takes it away.
fn set_lane(file: &mut BusFile, lane: String, is_on: bool) -> Result<(), String> {
    file.lanes.retain(|other| *other != lane);
    if is_on && file.lanes.len() >= LANES_MAX.get() as usize {
        return Err(format!("{lane} gets no lane: a bus has at most {}", LANES_MAX.get()));
    }
    file.lanes.extend(is_on.then_some(lane));
    Ok(())
}

fn is_full(file: &BusFile) -> bool {
    file.frames.len() >= FRAMES_MAX.get() as usize
}

fn full() -> String {
    format!("a bus keeps at most {} frames", FRAMES_MAX.get())
}

/// `frame` by its name, or by its identifier when it has none.
fn called(frame: &SavedFrame) -> &str {
    match frame.name.trim() {
        "" => frame.id.trim(),
        name => name,
    }
}

/// The changes that wait for the next write.
type Queue = Arc<Mutex<Vec<Edit>>>;

/// What a request for the file gave.
enum FileDone {
    /// The file as it is, with the DBC files of the project and the one that names the signals.
    Read(Result<BusFile, String>, Naming),
    /// The file as it was written, and the changes that could not be made in it.
    Kept(Result<(BusFile, Vec<String>), String>),
}

/// The bus's file as last read, with the changes on their way into it.
pub(crate) struct Kept {
    /// Where it lies in the project, or why nothing is kept now.
    path: Result<String, &'static str>,
    feed: Feed<FileDone, Failed, Changes>,
    /// The file; `None` until it was read.
    file: Option<Result<BusFile, String>>,
    /// The file with [Self::pending] made in it.
    seen: BusFile,
    queue: Queue,
    /// The changes not known to be written.
    pending: Vec<Edit>,
    naming: Arc<Naming>,
    /// Why the last changes were not made.
    problem: Option<String>,
}

impl Kept {
    /// The file at `path` of the project, over `api`: of the bus of a device, or of a recorded track. An error is why nothing
    /// is kept until [Self::at] says where.
    pub(crate) fn new(api: Api, path: Result<String, &'static str>) -> Self {
        Self {
            path,
            feed: sw_panels::following(api, |kind| matches!(kind, ChangeKind::Data)),
            file: None,
            seen: BusFile::default(),
            queue: Queue::default(),
            pending: Vec::new(),
            naming: Arc::default(),
            problem: None,
        }
    }

    /// The file lies at `path` from now on; it is read when that is another place than before.
    pub(crate) fn at(&mut self, ctx: &Context, path: Result<String, &'static str>) {
        if self.path != path {
            self.path = path;
            self.feed.read_within(ctx, Duration::ZERO);
        }
    }

    /// Whether the file was read, or why not.
    pub(crate) const fn is_read(&self) -> bool {
        self.file.is_some()
    }

    /// The file as it will be once every change is written.
    pub(crate) const fn seen(&self) -> &BusFile {
        &self.seen
    }

    /// The DBC files of the project, and what the chosen one says.
    pub(crate) fn naming(&self) -> &Naming {
        &self.naming
    }

    /// Why nothing can be changed in the file now; `None` when it can.
    pub(crate) fn off(&self) -> Option<&str> {
        if let Err(why) = &self.path {
            return Some(why);
        }
        match &self.file {
            None => Some("The bus's file is not read yet"),
            Some(Err(_)) => Some("The bus's file in the project cannot be read"),
            Some(Ok(_)) if self.pending.len() >= EDITS_MAX => Some("Too many changes wait to be written"),
            Some(Ok(_)) => None,
        }
    }

    /// Makes `edit` in the file. The controls that ask for it are off while [Self::off] says why.
    pub(crate) fn edit(&mut self, edit: Edit) {
        if let Some(why) = self.off() {
            self.problem = Some(why.to_owned());
            return;
        }
        self.problem = None;
        self.queue.lock().unwrap_or_else(PoisonError::into_inner).push(edit.clone());
        self.pending.push(edit);
        self.see();
    }

    /// Takes the answers that came and writes the changes that wait, one write at a time. True when the DBC file that names
    /// the signals is another one, or says something else.
    pub(crate) fn logic(&mut self, ctx: &Context, api: &Api) -> bool {
        let Ok(path) = self.path.clone() else { return false };
        let last = Arc::clone(&self.naming);
        let read = || sw_panels::run(api, Spec::read("can.file"), move |api| sw_panels::answered(read(api, path.clone(), last.clone())));
        let mut is_renamed = false;
        let done = self.feed.poll(ctx, read);
        let is_changed = !done.is_empty() || !self.pending.is_empty();
        for done in done {
            let is_write = !matches!(done, Ok(FileDone::Read(..)));
            is_renamed |= self.take(done);
            if is_write {
                self.feed.read_within(ctx, Duration::ZERO);
            }
        }
        if let Some(failure) = self.feed.read_failure() {
            self.file = Some(Err(failure.to_string()));
            self.seen = BusFile::default();
        }
        if self.feed.commands_waiting() == 0 {
            self.write(api);
        }
        if is_changed {
            self.see();
        }
        is_renamed
    }

    /// Takes the answer `done` to a read or a write. True when the signals are named by another file, or otherwise.
    fn take(&mut self, done: Result<FileDone, Failure<Failed>>) -> bool {
        match done {
            Ok(FileDone::Read(file, naming)) => {
                let is_renamed = !naming.is_same(&self.naming);
                self.naming = Arc::new(naming);
                // the write on its way tells the file it left
                if self.pending.is_empty() {
                    self.file = Some(file);
                }
                return is_renamed;
            }
            Ok(FileDone::Kept(Ok((file, refused)))) => {
                self.file = Some(Ok(file));
                self.problem = (!refused.is_empty()).then(|| refused.join("; "));
            }
            Ok(FileDone::Kept(Err(why))) => self.problem = Some(format!("The bus's file was not written: {why}")),
            Err(failure) => self.problem = Some(format!("The bus's file was not written: {failure}")),
        }
        false
    }

    /// Starts a write of the changes that wait, if any do.
    fn write(&mut self, api: &Api) {
        if self.queue.lock().unwrap_or_else(PoisonError::into_inner).is_empty() {
            self.pending.clear();
            return;
        }
        let Ok(path) = self.path.clone() else { return };
        let queue = Arc::clone(&self.queue);
        let keep = |api| sw_panels::answered(keep(api, path, queue));
        if let Err(full) = self.feed.send(|| sw_panels::spawn(api, "can.keep", keep)) {
            self.problem = Some(full.to_string());
        }
    }

    fn see(&mut self) {
        self.seen = match &self.file {
            Some(Ok(file)) => file.clone(),
            Some(Err(_)) | None => BusFile::default(),
        };
        for edit in &self.pending {
            // the write says what could not be made
            let _told_by_the_write = edit.clone().apply(&mut self.seen);
        }
    }

    /// The panel goes: what waits is still written.
    pub(crate) fn leave(&mut self, ctx: &Context, api: &Api) {
        if self.feed.commands_waiting() == 0 {
            self.write(api);
        }
        for command in self.feed.commands_mut() {
            request::outlive(ctx, std::mem::take(command));
        }
    }

    /// Says why the file is not read or was not written.
    pub(crate) fn trouble(&self, ui: &mut Ui) {
        if let (Ok(path), Some(Err(why))) = (&self.path, &self.file) {
            props::notice(ui, Tone::Crit, format!("{path} cannot be read, so nothing is saved there: {why}"));
        }
        if let Some(why) = &self.problem {
            props::notice(ui, Tone::Crit, why.as_str());
        }
    }
}

/// Reads the bus's file at `path`, and what names its signals, of which `last` is known.
async fn read(api: Caller, path: String, last: Arc<Naming>) -> FileDone {
    let file = file(&api, &path).await;
    let dbc = file.as_ref().ok().and_then(|file| file.dbc.clone());
    let naming = signals::naming(&api, dbc, &last).await;
    FileDone::Read(file, naming)
}

/// The file at `path` of the project; an empty one when it has none.
async fn file(api: &Caller, path: &str) -> Result<BusFile, String> {
    let Some(bytes) = request::read_file(api, path, FILE_MAX).await? else {
        return Ok(BusFile::default());
    };
    let text = String::from_utf8(bytes).map_err(|error| error.to_string())?;
    BusFile::parse(&text).map_err(|error: BusFileError| error.to_string())
}

/// Makes the changes of `queue` in the file at `path`, those too that come while it writes. A file that cannot be read is
/// left as it is.
async fn keep(api: Caller, path: String, queue: Queue) -> FileDone {
    let mut refused = Vec::new();
    let kept = write(&api, &path, &queue, &mut refused).await;
    if kept.is_err() {
        // what was not written is not tried again: the person is told
        drop(taken(&queue));
    }
    FileDone::Kept(kept.map(|file| (file, refused)))
}

/// Writes until `queue` is empty; the file as it is then. Changes that cannot be made in it go to `refused`.
async fn write(api: &Caller, path: &str, queue: &Queue, refused: &mut Vec<String>) -> Result<BusFile, String> {
    loop {
        let edits = taken(queue);
        let mut now = file(api, path).await?;
        if edits.is_empty() {
            return Ok(now);
        }
        refused.extend(edits.into_iter().filter_map(|edit| edit.apply(&mut now).err()));
        let text = now.text().map_err(|error| error.to_string())?;
        request::put_file(api, path, text.as_bytes(), true).await?;
    }
}

/// Every change that waits in `queue`, which is empty then.
fn taken(queue: &Queue) -> Vec<Edit> {
    std::mem::take(&mut *queue.lock().unwrap_or_else(PoisonError::into_inner))
}

/// What the person asks of a saved frame.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ask {
    /// To put it into the send bar.
    Load(Draft),
    /// To send it once.
    Send(Draft),
}

/// What the panel keeps between frames of the window for the list of saved frames.
#[derive(Default)]
pub(crate) struct SavedList {
    /// The name being typed for the frame that stood there.
    typed: Option<(Stood, String)>,
    /// The frame removed last.
    removed: Option<Stood>,
}

impl SavedList {
    /// Draws the button that saves `draft` in `kept`.
    pub(crate) fn save_button(ui: &mut Ui, kept: &mut Kept, draft: &Draft) {
        let frame = draft.saved();
        let why = kept.off().map(str::to_owned);
        let why = why.or_else(|| is_full(kept.seen()).then(full)).or_else(|| frame.as_ref().err().cloned());
        let save = ui.add_enabled(why.is_none(), Button::new("Save this frame"));
        let about = "Keeps the frame beside in the project, for this bus. Nothing is sent when the project is opened";
        if Tip::new("Save this frame").text(about).off_because(why).show(save).clicked()
            && let Ok(frame) = frame
        {
            kept.edit(Edit::Add(frame));
        }
    }

    /// Draws the frames saved in `kept` under a head with their count. `busy` says why none can be sent now.
    pub(crate) fn ui(&mut self, ui: &mut Ui, is_open: &mut bool, kept: &mut Kept, busy: Option<&str>) -> Option<Ask> {
        let count = kept.seen().frames.len().to_string();
        let about = "The frames the project keeps for this bus, to be sent again";
        let (now, asked) = section(ui, ("Saved frames", &count, about), *is_open, |ui| self.list(ui, kept, busy));
        *is_open = now;
        asked.flatten()
    }

    fn list(&mut self, ui: &mut Ui, kept: &mut Kept, busy: Option<&str>) -> Option<Ask> {
        let frames = kept.seen().frames.clone();
        if frames.is_empty() {
            props::hint(ui, "No frame is saved. Save this frame keeps the one above.");
        }
        let mut asked = None;
        for (at, frame) in frames.into_iter().enumerate() {
            asked = asked.or(self.row(ui, kept, &Stood { at, frame }, busy));
        }
        if let Some(removed) = &self.removed {
            let why = kept.off().map(str::to_owned).or_else(|| is_full(kept.seen()).then(full));
            let undo = ui.add_enabled(why.is_none(), Button::new("Undo remove"));
            let about = format!("Puts {} back where it stood", called(&removed.frame));
            if Tip::new("Undo remove").text(about).off_because(why).show(undo).clicked()
                && let Some(removed) = self.removed.take()
            {
                kept.edit(Edit::PutBack(removed));
            }
        }
        asked
    }

    fn row(&mut self, ui: &mut Ui, kept: &mut Kept, stood: &Stood, busy: Option<&str>) -> Option<Ask> {
        let nth = stood.at + 1;
        let (off, draft) = (kept.off().map(str::to_owned), Draft::of(&stood.frame));
        let wrong = draft.frame().err();
        ui.horizontal_wrapped(|ui| {
            if let Some(edit) = self.name_field(ui, stood, off.as_deref()) {
                kept.edit(edit);
            }
            let text = format!("{}  {}", stood.frame.id.trim(), stood.frame.data.trim());
            let load = ui.add(Button::new(RichText::new(&text).monospace()).frame(false));
            name(&load, Role::Button, &format!("Saved {nth}: {text}"));
            let load = Tip::new(called(&stood.frame))
                .text("A click puts it into the bar above, without sending it")
                .show(load);
            let why = busy.map(str::to_owned).or(wrong);
            let send = ui.add_enabled(why.is_none(), Button::new("Send"));
            name(&send, Role::Button, &format!("Send saved {nth}"));
            let send = Tip::new("Send").text("Sends it once on the bus").off_because(why).show(send);
            // spirit-level: allow(ui-destructive-unconfirmed) Undo remove below the list puts it back
            let remove = ui.add_enabled(off.is_none(), Button::new("Remove"));
            name(&remove, Role::Button, &format!("Remove saved {nth}"));
            let about = "Takes it out of the project; Undo remove puts it back";
            if Tip::new("Remove").text(about).off_because(off).show(remove).clicked() {
                self.removed = Some(stood.clone());
                kept.edit(Edit::Remove(stood.clone()));
            }
            if send.clicked() {
                Some(Ask::Send(draft))
            } else {
                load.clicked().then_some(Ask::Load(draft))
            }
        })
        .inner
    }

    /// The field of the frame's name, which is kept once the field is left.
    fn name_field(&mut self, ui: &mut Ui, stood: &Stood, off: Option<&str>) -> Option<Edit> {
        let mut text = match &self.typed {
            Some((typing, text)) if typing == stood => text.clone(),
            _ => stood.frame.name.clone(),
        };
        let edit = TextEdit::singleline(&mut text).hint_text("name").char_limit(NAME_MAX).desired_width(NAME_WIDTH);
        let edit = ui.add_enabled(off.is_none(), edit.id_salt(("can.saved.name", stood.at)));
        name(&edit, Role::TextInput, &format!("Name of saved {}", stood.at + 1));
        let edit = Tip::new("Name").text("What the frame is called: wake up").off_because(off).show(edit);
        if edit.changed() {
            self.typed = Some((stood.clone(), text));
        }
        if !edit.lost_focus() {
            return None;
        }
        let (typed, text) = self.typed.take_if(|(typing, _)| typing == stood)?;
        (typed.frame.name != text).then_some(Edit::Rename(typed, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: &str) -> SavedFrame {
        SavedFrame { id: id.to_owned(), ..SavedFrame::default() }
    }

    fn file(ids: &[&str]) -> BusFile {
        BusFile {
            frames: ids.iter().map(|id| frame(id)).collect(),
            ..BusFile::default()
        }
    }

    fn ids(file: &BusFile) -> Vec<&str> {
        file.frames.iter().map(|frame| frame.id.as_str()).collect()
    }

    #[test]
    fn a_change_finds_its_frame_where_another_writer_moved_it() {
        let second = Stood { at: 1, frame: frame("0x2") };
        let mut now = file(&["0x9", "0x1", "0x2"]);
        Edit::Rename(second.clone(), "wake".to_owned()).apply(&mut now).expect("it is there");
        assert_eq!(now.frames[2].name, "wake");
        let gone = Edit::Remove(second.clone()).apply(&mut now).expect_err("it has another name now");
        assert!(gone.contains("0x2"), "{gone}");
        assert_eq!(ids(&now), ["0x9", "0x1", "0x2"], "nothing else was removed in its place");
        let mut now = file(&["0x1", "0x2", "0x3"]);
        Edit::Remove(second.clone()).apply(&mut now).expect("it is there");
        Edit::PutBack(second).apply(&mut now).expect("there is room");
        assert_eq!(ids(&now), ["0x1", "0x2", "0x3"]);
    }

    #[test]
    fn a_bus_takes_no_more_than_its_file_holds() {
        let mut full = BusFile {
            frames: vec![frame("0x1"); FRAMES_MAX.get() as usize],
            lanes: (0..LANES_MAX.get()).map(|lane| format!("Engine.S{lane}")).collect(),
            ..BusFile::default()
        };
        assert!(Edit::Add(frame("0x2")).apply(&mut full).is_err());
        assert!(Edit::Lane("Engine.More".to_owned(), true).apply(&mut full).is_err());
        Edit::Lane("Engine.S0".to_owned(), true).apply(&mut full).expect("it has a lane already");
        Edit::Lane("Engine.S0".to_owned(), false).apply(&mut full).expect("a lane less");
        assert!(full.text().is_ok(), "the file still writes");
    }
}
