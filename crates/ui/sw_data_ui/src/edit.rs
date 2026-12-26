//! What a person changes of an entry at the page: its path, its note, whether it is there; and a note or a table typed in (DATA-1).
//!
//! A form stands over what the Inspector's place tells, never in a window over the work. It stays until it is saved or
//! cancelled, also while another entry is picked.

mod typed;

use crate::list;
use egui::{Id, TextEdit, Ui};
use sw_api::sw_api_types::{DATA_PATH_MAX, DataPathOwned, DataRoot};
use sw_api::sw_data_api::{Data as _, EntryChangeOwned, EntryInfoOwned, NOTE_MAX, NewPartOwned, PART_TEXT_MAX, PartContentOwned};
use sw_api::sw_script_api::SCRIPT_NAME_MAX;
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

/// What is typed.
enum Form {
    /// The path of the entry below its root.
    Path { of: DataPathOwned, typed: String },
    /// The note of the entry.
    Note { of: DataPathOwned, typed: String },
    /// A note that is not there yet, a file of its own.
    NewNote { name: String, typed: String },
    /// A table that is not there yet.
    Table(TypedTable),
}

/// The form open, and the command it sent.
pub(crate) struct Editor {
    api: Api,
    form: Option<Form>,
    is_changed: bool,
    /// Answers the entry to pick.
    sent: Option<Promise<Option<DataPathOwned>, Failed>>,
    refused: Option<String>,
}

impl Editor {
    pub(crate) fn new(api: Api) -> Self {
        Self { api, form: None, is_changed: false, sent: None, refused: None }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.form.is_some()
    }

    pub(crate) fn rename(&mut self, entry: &EntryInfoOwned) {
        let typed = list::below_root(entry).to_owned();
        self.open(Form::Path { of: entry.path.clone(), typed });
    }

    /// Opens the note of `entry`, which is `note` now; `None` where it is not read yet.
    pub(crate) fn note(&mut self, entry: &EntryInfoOwned, note: Option<&str>) {
        match note {
            Some(note) => self.open(Form::Note { of: entry.path.clone(), typed: note.to_owned() }),
            None => self.refused = Some("Its note is not read yet: try again in a moment".to_owned()),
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
            self.refused = Some("Save or cancel what is typed here first".to_owned());
            return;
        }
        (self.form, self.refused) = (Some(form), None);
    }

    fn close(&mut self) {
        (self.form, self.is_changed, self.refused) = (None, false, None);
    }

    /// Whether a command may be sent; if not, it is said.
    fn may_send(&mut self) -> bool {
        let is_free = self.sent.is_none();
        self.refused = (!is_free).then(|| "The last change is still on its way: try again in a moment".to_owned());
        is_free
    }

    /// Brings in what the project keeps of an older version.
    pub(crate) fn bring_in_old(&mut self) {
        if !self.may_send() {
            return;
        }
        self.sent = Some(sw_panels::run(&self.api, Spec::command("data.bring_in_old"), |caller| async move {
            caller.data().bring_in_old(&caller.cx()).await?;
            Ok(None)
        }));
    }

    pub(crate) fn remove(&mut self, path: DataPathOwned) {
        if !self.may_send() {
            return;
        }
        self.sent = Some(sw_panels::run(&self.api, Spec::command("data.remove"), move |caller| {
            let path = path.clone();
            async move {
                let paths = MaxLen::new(vec![path]).expect("one path is within PATHS_MAX");
                caller.data().remove(&caller.cx(), paths).await?;
                Ok(None)
            }
        }));
    }

    /// Takes the answer of the command sent; the entry to pick, once it is there.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Option<DataPathOwned> {
        let sent = self.sent.as_mut()?;
        if sent.is_waiting() {
            ctx.request_repaint();
            return None;
        }
        let answer = sent.take();
        self.sent = None;
        match answer? {
            Ok(to_pick) => {
                // an entry removed leaves the form of another one open
                if to_pick.is_some() {
                    self.close();
                }
                to_pick
            }
            Err(error) => {
                self.refused = Some(error.to_string());
                None
            }
        }
    }

    /// Draws the form open, and why the last change was refused.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        let mut saves = false;
        let mut cancels = false;
        if let Some(form) = &mut self.form {
            let (title, about) = form.title();
            ui.section_header(title, about);
            self.is_changed |= form.ui(ui);
            let off = if self.sent.is_some() {
                Some("It is being saved".to_owned())
            } else {
                form.problem()
            };
            ui.horizontal(|ui| {
                saves = ui
                    .add(ActionButton::new("Save", "Changes the project; undo takes it back").disabled_because(off))
                    .clicked();
                cancels = ui.add(ActionButton::new("Cancel", "Closes this and keeps the project as it is")).clicked();
            });
        }
        if let Some(why) = &self.refused {
            ve_theme::props::notice(ui, Tone::Crit, sw_panels::shown(why));
        }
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
            Self::Note { .. } => ("Write a note", "What the next person should know of the entry"),
            Self::NewNote { .. } => ("New note", "A text in Markdown, kept as a file of the project"),
            Self::Table(_) => ("New table", "A table typed in here: its columns, then its rows"),
        }
    }

    /// Draws the fields; whether one was changed.
    fn ui(&mut self, ui: &mut Ui) -> bool {
        match self {
            Self::Path { of, typed } => {
                ui.muted_label(sw_panels::shown_name(of.0.as_str()));
                line(ui, "New name", "A / makes a folder: sweeps/efficiency", typed)
            }
            Self::Note { of, typed } => {
                ui.muted_label(sw_panels::shown_name(of.0.as_str()));
                text(ui, "Note of the entry", "Kept with the entry. Enter begins a new line", typed, NOTE_MAX)
            }
            Self::NewNote { name, typed } => {
                let is_named = line(ui, "Name of the note", "A / makes a folder: bench/first run", name);
                is_named | text(ui, "Text", "Markdown: # begins a heading, - an item of a list", typed, PART_TEXT_MAX)
            }
            Self::Table(table) => table.ui(ui),
        }
    }

    /// Why it cannot be saved as it is.
    fn problem(&self) -> Option<String> {
        match self {
            Self::Path { of, typed } => match path_as(of, typed) {
                Ok(to) if to == *of => Some("The name is the one it has".to_owned()),
                Ok(_) => None,
                Err(why) => Some(why),
            },
            Self::Note { typed, .. } => (typed.len() > NOTE_MAX).then(|| format!("A note has at most {NOTE_MAX} bytes")),
            Self::NewNote { name, typed } => new_note(name, typed).err(),
            Self::Table(table) => table.read().err(),
        }
    }

    fn save(&self, api: &Api) -> Result<Promise<Option<DataPathOwned>, Failed>, String> {
        let nothing = EntryChangeOwned { path: None, note: None, conditions: None, limits: None };
        let (of, change, to) = match self {
            Self::Path { of, typed } => {
                let to = path_as(of, typed)?;
                (of, EntryChangeOwned { path: Some(to.clone()), ..nothing }, to)
            }
            Self::Note { of, typed } => {
                let note = MaxLen::new(typed.clone()).map_err(|why| why.to_string())?;
                (of, EntryChangeOwned { note: Some(note), ..nothing }, of.clone())
            }
            Self::NewNote { name, typed } => return Ok(put(api, new_note(name, typed)?)),
            Self::Table(table) => return Ok(table.read()?.make(api)),
        };
        let of = of.clone();
        Ok(sw_panels::run(api, Spec::command("data.set"), move |caller| {
            let (of, change, to) = (of.clone(), change.clone(), to.clone());
            async move {
                caller.data().set(&caller.cx(), of, change).await?;
                Ok(Some(to))
            }
        }))
    }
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
    })
}

/// Puts `file`, which is one part, into the project of `api`; answers its path.
fn put(api: &Api, file: NewPartOwned) -> Promise<Option<DataPathOwned>, Failed> {
    sw_panels::run(api, Spec::command("data.put_file"), move |caller| {
        let file = file.clone();
        async move {
            let path = file.path.clone();
            caller.data().put_file(&caller.cx(), file).await?;
            Ok(Some(path))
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
        .id_salt(("sw_data_ui.edit", label))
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
        .id_salt(("sw_data_ui.edit", label))
        .char_limit(chars_max)
        .desired_rows(NOTE_LINES)
        .desired_width(f32::INFINITY);
    let field = ui.add(field);
    name(ui, field.id, label);
    let is_changed = field.changed();
    Tip::new(label).text(about).show(field);
    is_changed
}
