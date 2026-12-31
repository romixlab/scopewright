//! What a person changes of an entry at the page: its path, its note, whether it is there; and a note or a table typed in (DATA-1).
//!
//! A form stands over the details of the entry picked, never in a window over the work. It stays until it is saved or
//! cancelled, also while another entry is picked.

mod places;
mod reveal;
mod typed;

pub(crate) use places::Copy;

use crate::finder::Place;
use crate::list;
use egui::{Id, TextEdit, Ui};
use places::{Copying, Ended};
use reveal::{Reveal, field_id};
use sw_api::sw_api_types::{DATA_PATH_MAX, DATA_PLACE_NAME_MAX, DataPathOwned, DataRoot};
use sw_api::sw_data_api::{Data as _, EntryChangeOwned, EntryInfoOwned, NOTE_MAX, NewPartOwned, PART_TEXT_MAX, PartContentOwned};
use sw_api::sw_script_api::SCRIPT_NAME_MAX;
use sw_api::sw_session_api::JobId;
use sw_panels::{Api, Failed};
use typed::TypedTable;
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// What the name of a note ends in.
const NOTE_ENDING: &str = ".md";
/// The lines a note's field shows.
const NOTE_LINES: usize = 5;

/// The labels of the fields that a form opens with.
const NEW_NAME: &str = "New name";
const NOTE_OF_ENTRY: &str = "Note of the entry";
const NOTE_NAME: &str = "Name of the note";
const PLACE_NAME: &str = "Name of the place";

/// What is typed.
enum Form {
    /// The path of the entry below its root.
    Path { of: DataPathOwned, typed: String },
    /// The path of an entry of this PC below its root.
    PathOnPc { of: DataPathOwned, typed: String },
    /// An entry of this PC to remove for good.
    RemoveOnPc(DataPathOwned),
    /// The note of the entry.
    Note { of: DataPathOwned, typed: String },
    /// A new note, a file of its own.
    NewNote { name: String, typed: String },
    /// A table that is not there yet.
    Table(TypedTable),
    /// A folder or a project to attach under a name.
    Attach { name: String, path: String },
    /// A copy of an entry whose place is taken.
    Replace(Copy),
}

/// What a command sent came to.
enum Done {
    /// The project changed; there is nothing to pick.
    Changed,
    /// The entry to pick.
    Pick(DataPathOwned),
    /// This copy goes on as a job.
    Goes(Copy, JobId),
    /// The places changed; this one is shown now.
    Shows(Place),
    /// The entry of this PC to pick; none where it was removed.
    OnPc(Option<DataPathOwned>),
    /// An entry lies where this copy goes.
    IsThere(Copy),
}

/// A command on its way.
type Sent = Promise<Done, Failed>;

/// The name of a place attached.
pub(crate) type PlaceName = MaxLen<String, DATA_PLACE_NAME_MAX>;

/// What the page shows after a change.
pub(crate) enum Show {
    /// This entry of the project.
    Entry(DataPathOwned),
    /// What this place keeps.
    Place(Place),
    /// This entry of this PC.
    OnPc(DataPathOwned),
}

/// The form open, and the command it sent.
pub(crate) struct Editor {
    api: Api,
    form: Option<Form>,
    is_changed: bool,
    sent: Option<Sent>,
    refused: Option<String>,
    /// The copy that goes on.
    copying: Option<Copying>,
    /// What the last copy came to.
    says: Option<&'static str>,
    /// Transient: what the next frame brings into sight, for a click further down.
    reveal: Option<Reveal>,
    /// Transient: something is asked or said here since the page asked last, for a person who may have it out of sight.
    is_needed: bool,
}

impl Editor {
    pub(crate) fn new(api: Api) -> Self {
        Self {
            api,
            form: None,
            is_changed: false,
            sent: None,
            refused: None,
            copying: None,
            says: None,
            reveal: None,
            is_needed: false,
        }
    }

    /// Whether a form opened, a copy began, or something was refused since the last call.
    pub(crate) fn take_need(&mut self) -> bool {
        core::mem::take(&mut self.is_needed)
    }

    /// Whether anything is asked or said here.
    pub(crate) fn has_to_say(&self) -> bool {
        self.is_open() || self.refused.is_some() || self.copying.is_some() || self.says.is_some()
    }

    pub(crate) fn is_open(&self) -> bool {
        self.form.is_some()
    }

    pub(crate) fn rename(&mut self, entry: &EntryInfoOwned, place: &Place) {
        let (of, typed) = (entry.path.clone(), list::below_root(entry).to_owned());
        self.open(if *place == Place::Pc {
            Form::PathOnPc { of, typed }
        } else {
            Form::Path { of, typed }
        });
    }

    /// Opens the note of `entry`, which is `note` now; `None` where it is not read yet.
    pub(crate) fn note(&mut self, entry: &EntryInfoOwned, note: Option<&str>) {
        match note {
            Some(note) => self.open(Form::Note { of: entry.path.clone(), typed: note.to_owned() }),
            None => self.refuse("Its note is not read yet: try again in a moment"),
        }
    }

    pub(crate) fn new_table(&mut self) {
        self.open(Form::Table(TypedTable::default()));
    }

    pub(crate) fn new_note(&mut self) {
        self.open(Form::NewNote { name: String::new(), typed: String::new() });
    }

    /// Opens `form`, unless what is typed in the one that is open would be lost.
    fn open(&mut self, form: Form) {
        if self.is_changed || self.sent.is_some() {
            self.refuse("Save or cancel what is typed here first");
            return;
        }
        (self.form, self.refused, self.says) = (Some(form), None, None);
        (self.reveal, self.is_needed) = (Some(Reveal::Opened), true);
    }

    /// Says `why` a click did nothing, where the person sees it.
    fn refuse(&mut self, why: &str) {
        (self.refused, self.reveal, self.is_needed) = (Some(why.to_owned()), Some(Reveal::Refused), true);
    }

    fn close(&mut self) {
        (self.form, self.is_changed, self.refused) = (None, false, None);
    }

    /// Whether a command may be sent; if not, it is said.
    fn may_send(&mut self) -> bool {
        let is_free = self.sent.is_none();
        (self.says, self.refused) = (None, None);
        if !is_free {
            self.refuse("The last change is still on its way: try again in a moment");
        }
        is_free
    }

    /// Brings in what the project keeps of an older version.
    pub(crate) fn bring_in_old(&mut self) {
        if !self.may_send() {
            return;
        }
        self.sent = Some(sw_panels::run(&self.api, Spec::command("data.bring_in_old"), |caller| async move {
            caller.data().bring_in_old(&caller.cx()).await?;
            Ok(Done::Changed)
        }));
    }

    /// Removes the entry at `path` of `place`; one of this PC, which no undo brings back, after a question.
    pub(crate) fn remove(&mut self, path: DataPathOwned, place: &Place) {
        if *place == Place::Pc {
            return self.open(Form::RemoveOnPc(path));
        }
        if !self.may_send() {
            return;
        }
        self.sent = Some(sw_panels::run(&self.api, Spec::command("data.remove"), move |caller| {
            let path = path.clone();
            async move {
                let paths = MaxLen::new(vec![path]).expect("one path is within PATHS_MAX");
                caller.data().remove(&caller.cx(), paths).await?;
                Ok(Done::Changed)
            }
        }));
    }

    pub(crate) fn attach(&mut self) {
        self.open(Form::Attach { name: String::new(), path: String::new() });
    }

    /// Lets go of the place attached as `name`.
    pub(crate) fn detach(&mut self, name: PlaceName) {
        if self.may_send() {
            self.sent = Some(places::detach(&self.api, name));
        }
    }

    /// Makes `copy`; where an entry lies there already, it asks first.
    pub(crate) fn copy(&mut self, copy: &Copy) {
        if self.may_copy() {
            self.sent = Some(copy.send(&self.api, false));
        }
    }

    /// Whether a copy may begin; if not, it is said.
    fn may_copy(&mut self) -> bool {
        if self.copying.is_some() {
            self.refuse("A copy goes on: wait for its end, or stop it");
            return false;
        }
        self.may_send()
    }

    /// Asks where the file at `path` goes, and writes it there.
    pub(crate) fn take_out(&mut self, ctx: &egui::Context, path: DataPathOwned) {
        let Some(picker) = sw_export_ui::picker(ctx) else {
            self.refuse("This window can ask for no file");
            return;
        };
        if self.may_copy() {
            self.sent = Some(places::take_out(&self.api, picker.as_ref(), path));
        }
    }

    /// Opens a copy of the file at `path` in another program.
    pub(crate) fn open_outside(&mut self, path: DataPathOwned) {
        if self.may_send() {
            self.sent = Some(places::open_outside(&self.api, path));
        }
    }

    /// Takes the answer of the command sent and what a copy came to; what to show, once it is there.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Option<Show> {
        self.poll_copy(ctx).or_else(|| self.poll_sent())
    }

    fn poll_copy(&mut self, ctx: &egui::Context) -> Option<Show> {
        let ended = self.copying.as_mut()?.poll(&self.api, ctx)?;
        self.copying = None;
        match ended {
            Ended::Taken(path) => return Some(Show::Entry(path)),
            Ended::Made(says) => self.says = Some(says),
            Ended::Stopped => self.says = Some("The copy was stopped"),
            Ended::Failed(why) => (self.refused, self.is_needed) = (Some(why), true),
        }
        None
    }

    fn poll_sent(&mut self) -> Option<Show> {
        let sent = self.sent.as_mut()?;
        if sent.is_waiting() {
            return None;
        }
        let answer = sent.take();
        self.sent = None;
        match answer? {
            Ok(done) => self.finish(done),
            Err(error) => {
                (self.refused, self.is_needed) = (Some(error.to_string()), true);
                None
            }
        }
    }

    /// Closes the form that a command came from which is `done`, and says what the page shows now.
    fn finish(&mut self, done: Done) -> Option<Show> {
        match done {
            // an entry removed leaves the form of another one open
            Done::Changed => None,
            Done::Pick(path) => {
                self.close();
                Some(Show::Entry(path))
            }
            Done::OnPc(path) => {
                self.close();
                path.map(Show::OnPc)
            }
            Done::Shows(place) => {
                if matches!(self.form, Some(Form::Attach { .. })) {
                    self.close();
                }
                Some(Show::Place(place))
            }
            Done::Goes(copy, job) => {
                // the form of another entry stays open
                if matches!(self.form, Some(Form::Replace(_))) {
                    self.close();
                }
                (self.copying, self.is_needed) = (Some(Copying::new(copy, job)), true);
                None
            }
            Done::IsThere(copy) => {
                self.open(Form::Replace(copy));
                None
            }
        }
    }

    /// Draws the form open, and why the last change was refused.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        let mut saves = false;
        let mut cancels = false;
        let top = ui.cursor().min;
        let reveal = self.reveal.take();
        if let Some(form) = &mut self.form {
            reveal::take_cursor(ui, reveal, form.first_field());
            let (title, about) = form.title();
            ui.section_header(title, about);
            self.is_changed |= form.ui(ui);
            let off = if self.sent.is_some() {
                Some("It is being saved".to_owned())
            } else {
                form.problem()
            };
            let (save, does) = form.save_button();
            ui.horizontal(|ui| {
                saves = ui.add(ActionButton::new(save, does).disabled_because(off)).clicked();
                cancels = ui.add(ActionButton::new("Cancel", "Closes this and changes nothing")).clicked();
            });
        }
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Crit, sw_panels::shown(why));
        }
        if let Some(copying) = &mut self.copying {
            copying.ui(&self.api, ui);
        }
        if let Some(says) = self.says {
            ui.muted_label(says);
        }
        reveal::scroll(ui, reveal, top);
        if saves {
            self.save();
        } else if cancels {
            self.close();
        }
    }

    fn save(&mut self) {
        let Some(form) = &self.form else { return };
        self.refused = None;
        match form.save(&self.api) {
            Ok(sent) => self.sent = Some(sent),
            Err(why) => self.refused = Some(why),
        }
    }
}

impl Form {
    const fn title(&self) -> (&'static str, &'static str) {
        match self {
            Self::Path { .. } => ("Rename or move", "The entry keeps its history, and undo brings the old name back"),
            Self::PathOnPc { .. } => (
                "Rename or move on this PC",
                "Every project finds it under the new name. Undo does not take that back",
            ),
            Self::RemoveOnPc(_) => ("Remove from this PC", "No project finds it here any more; copies in projects stay"),
            Self::Note { .. } => ("Write a note", "What the next person should know of the entry"),
            Self::NewNote { .. } => ("New note", "A text in Markdown, kept as a file of the project"),
            Self::Table(_) => ("New table", "A table typed in here: its columns, then its rows"),
            Self::Attach { .. } => ("Attach a place", "A folder, or the data of another project, shown here to read"),
            Self::Replace(copy) => (copy.is_there(), "The name is in use where the copy goes"),
        }
    }

    /// The label of the button that saves, and what it does.
    const fn save_button(&self) -> (&'static str, &'static str) {
        match self {
            Self::Attach { .. } => ("Attach", "Shows the place beside this PC, in every project; nothing there is changed"),
            Self::Replace(copy) => ("Replace", copy.replaces()),
            Self::PathOnPc { .. } => ("Save", "Renames the entry on this PC. Undo does not take that back"),
            Self::RemoveOnPc(_) => ("Remove for good", "Deletes the entry on this PC. Undo does not bring it back"),
            _ => ("Save", "Changes the project; undo takes it back"),
        }
    }

    /// The label of the field to type in first; `None` where nothing is typed.
    const fn first_field(&self) -> Option<&'static str> {
        match self {
            Self::Path { .. } | Self::PathOnPc { .. } => Some(NEW_NAME),
            Self::Note { .. } => Some(NOTE_OF_ENTRY),
            Self::NewNote { .. } => Some(NOTE_NAME),
            Self::Table(_) => Some(typed::TABLE_NAME),
            Self::Attach { .. } => Some(PLACE_NAME),
            Self::RemoveOnPc(_) | Self::Replace(_) => None,
        }
    }

    /// Draws the fields; whether one was changed.
    fn ui(&mut self, ui: &mut Ui) -> bool {
        match self {
            Self::Path { of, typed } | Self::PathOnPc { of, typed } => {
                ui.muted_label(sw_panels::shown_name(of.0.as_str()));
                line(ui, NEW_NAME, "A / makes a folder: sweeps/efficiency", typed)
            }
            Self::Note { of, typed } => {
                ui.muted_label(sw_panels::shown_name(of.0.as_str()));
                text(ui, NOTE_OF_ENTRY, "Kept with the entry. Enter begins a new line", typed, NOTE_MAX)
            }
            Self::NewNote { name, typed } => {
                let is_named = line(ui, NOTE_NAME, "A / makes a folder: bench/first run", name);
                is_named | text(ui, "Text", "Markdown: # begins a heading, - an item of a list", typed, PART_TEXT_MAX)
            }
            Self::Table(table) => table.ui(ui),
            Self::Attach { name, path } => {
                let is_named = line(ui, PLACE_NAME, "What it is called in the list: lab drive", name);
                is_named | line(ui, "Folder or project file", "Its whole path on this PC: /mnt/lab/measured", path)
            }
            Self::RemoveOnPc(path) => {
                ui.muted_label(sw_panels::shown_name(path.0.as_str()));
                false
            }
            Self::Replace(copy) => {
                ui.muted_label(sw_panels::shown_name(copy.path().0.as_str()));
                false
            }
        }
    }

    /// Why it cannot be saved as it is.
    fn problem(&self) -> Option<String> {
        match self {
            Self::Path { of, typed } | Self::PathOnPc { of, typed } => match path_as(of, typed) {
                Ok(to) if to == *of => Some("The name is the one it has".to_owned()),
                Ok(_) => None,
                Err(why) => Some(why),
            },
            Self::Note { typed, .. } => (typed.len() > NOTE_MAX).then(|| format!("A note has at most {NOTE_MAX} bytes")),
            Self::NewNote { name, typed } => new_note(name, typed).err(),
            Self::Table(table) => table.read().err(),
            Self::Attach { name, path } => places::named(name, path).err(),
            Self::Replace(_) | Self::RemoveOnPc(_) => None,
        }
    }

    fn save(&self, api: &Api) -> Result<Sent, String> {
        match self {
            Self::Path { of, typed } => path_as(of, typed).map(|to| {
                let change = EntryChangeOwned { path: Some(to.clone()), ..unchanged() };
                set(api, (of.clone(), to), change)
            }),
            Self::Note { of, typed } => {
                let note = MaxLen::new(typed.clone()).map_err(|why| why.to_string());
                note.map(|note| set(api, (of.clone(), of.clone()), EntryChangeOwned { note: Some(note), ..unchanged() }))
            }
            Self::NewNote { name, typed } => new_note(name, typed).map(|note| put(api, note)),
            Self::Table(table) => table.read().map(|table| table.make(api)),
            Self::Attach { name, path } => places::named(name, path).map(|place| places::attach(api, place)),
            Self::PathOnPc { of, typed } => path_as(of, typed).map(|to| places::rename(api, of.clone(), to)),
            Self::RemoveOnPc(path) => Ok(places::remove(api, path.clone())),
            Self::Replace(copy) => Ok(copy.send(api, true)),
        }
    }
}

const fn unchanged() -> EntryChangeOwned {
    EntryChangeOwned { path: None, note: None, conditions: None, limits: None }
}

/// Makes `change` to the entry `of`, which lies at `to` then; answers that path.
fn set(api: &Api, (of, to): (DataPathOwned, DataPathOwned), change: EntryChangeOwned) -> Sent {
    sw_panels::run(api, Spec::command("data.set"), move |caller| {
        let (of, change, to) = (of.clone(), change.clone(), to.clone());
        async move {
            caller.data().set(&caller.cx(), of, change).await?;
            Ok(Done::Pick(to))
        }
    })
}

/// The file of the note `typed`, called `name`, or what is missing of it.
fn new_note(name: &str, typed: &str) -> Result<NewPartOwned, String> {
    let is_named = name.trim().is_empty() || name.ends_with(NOTE_ENDING);
    let path = path_under(DataRoot::Files, &format!("{name}{}", if is_named { "" } else { NOTE_ENDING }))?;
    if typed.trim().is_empty() {
        return Err("Write something first".to_owned());
    }
    let content = MaxLen::new(typed.to_owned()).map_err(|_long| format!("A note has at most {PART_TEXT_MAX} bytes"))?;
    Ok(NewPartOwned {
        path,
        at: Bytes::new(0),
        content: PartContentOwned::Text(content),
        is_last: true,
        replace: false,
        whole: None,
    })
}

/// Puts `file`, which is one part, into the project of `api`; answers its path.
fn put(api: &Api, file: NewPartOwned) -> Sent {
    sw_panels::run(api, Spec::command("data.put_file"), move |caller| {
        let file = file.clone();
        async move {
            let path = file.path.clone();
            caller.data().put_file(&caller.cx(), file).await?;
            Ok(Done::Pick(path))
        }
    })
}

/// The path `typed` below the root of `of`.
fn path_as(of: &DataPathOwned, typed: &str) -> Result<DataPathOwned, String> {
    path_under(DataRoot::split(of.0.as_str()).map_or(DataRoot::Data, |(root, _)| root), typed)
}

/// The path of the name `typed` under `root`, or why it is none.
fn path_under(root: DataRoot, typed: &str) -> Result<DataPathOwned, String> {
    if typed.trim().is_empty() {
        return Err("Type a name first".to_owned());
    }
    for part in typed.split('/') {
        sw_data::names::check(part).map_err(|why| format!("\"{}\" can't be a part of the name: {why}", sw_panels::shown_name(part)))?;
    }
    if root == DataRoot::Scripts && typed.len() > SCRIPT_NAME_MAX {
        return Err(format!("With its folders a script's name has at most {SCRIPT_NAME_MAX} bytes"));
    }
    let path = format!("{}{typed}", root.prefix());
    if DataRoot::split(&path).is_none() {
        return Err(format!("With its folders a name has at most {DATA_PATH_MAX} bytes"));
    }
    MaxLen::new(path).map(DataPathOwned).map_err(|why| why.to_string())
}

/// Names the field `id` for a screen reader and a test.
fn name(ui: &Ui, id: Id, label: &str) {
    ui.ctx().accesskit_node_builder(id, |node| node.set_label(label));
}

/// A field of one line, `label` over it; whether it was changed.
fn line(ui: &mut Ui, label: &'static str, about: &'static str, typed: &mut String) -> bool {
    ui.muted_label(label);
    let field = TextEdit::singleline(typed)
        .id(field_id(ui, label))
        .char_limit(DATA_PATH_MAX)
        .desired_width(f32::INFINITY);
    let field = ui.add(field);
    name(ui, field.id, label);
    let is_changed = field.changed();
    Tip::new(label).text(about).show(field);
    is_changed
}

/// A field of several lines, `label` over it; whether it was changed.
fn text(ui: &mut Ui, label: &'static str, about: &'static str, typed: &mut String, chars_max: usize) -> bool {
    ui.muted_label(label);
    let field = TextEdit::multiline(typed)
        .id(field_id(ui, label))
        .char_limit(chars_max)
        .desired_rows(NOTE_LINES)
        .desired_width(f32::INFINITY);
    let field = ui.add(field);
    name(ui, field.id, label);
    let is_changed = field.changed();
    Tip::new(label).text(about).show(field);
    is_changed
}
