//! Files taken into a project's data in a window (DATA-6, DATA-15): the person picks one or many, says how they are read and
//! what of them is taken in. Many, or a folder, have [one window](many).
//!
//! The windows are [sw_import_ui]'s and only draw; the work is [sw_imports]'s, on threads. Here one is put to the other. A
//! project has one such window at a time, which shows while the project is in front. What is large, or takes from the room that
//! is kept free, is asked for before it is taken in.

mod asking;
mod labspec;
mod many;

use crate::data_outside::not_taken;
use asking::{Asked, Asking};
use eframe::egui::{self, Context};
use many::{Goes, OfMany};
use std::time::Duration;
use sw_api::sw_api_types::{DataPathOwned, SessionId};
use sw_api::sw_data_api::{ImportAsOwned, ImportFromOwned, ImportPreviewOwned, NewImportOwned, StepRefOwned};
use sw_api::sw_session_api::OpenedFile;
use sw_commands::Commands;
use sw_data::import::ReaderId;
use sw_import_ui::{FileImportWindow, FileImportWish, FileTakeIn, FileTakeSound, ImportSource, ImportWindow, ImportWish};
use sw_imports::{FileBytes as _, From, Given, ImportError, Imports, Looked, Many, Part, Picked, Running, TakeIn, refused_setting};
use sw_session_ui::{Notice, PickedData, ReaderChoices};
use ve_theme::Tone;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Index};

/// How often work that runs is looked at.
pub(crate) const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// Why a text makes no track.
const NO_TRACKS: &str = "Making a track of a text is not built yet. Take it in as a table";

/// The imports open in one window of the app.
pub(crate) struct DataImports {
    open: Vec<Import>,
    /// What the person set of a reader last, for the next file.
    choices: ReaderChoices,
    /// Imports whose window was closed, by the name of the file: only how each ended is told.
    left: Vec<(String, Left)>,
    /// The sessions whose window the person closed in the last frame.
    closed: Vec<SessionId>,
    /// The sounds the session reads since they were last asked for, by the name of the file.
    sounds: Vec<(String, OpenedFile)>,
}

/// A file whose window is to open.
pub(crate) struct Opens {
    /// What it is called in what is told of it.
    pub(crate) name: String,
    pub(crate) from: From,
    pub(crate) first: First,
}

/// What the window of a file starts with.
#[derive(Default)]
pub(crate) enum First {
    /// What fits the file best.
    #[default]
    Best,
    /// The person wants it kept as it is.
    Kept,
    /// The importer that the person chose in the menu.
    With(ReaderId),
}

impl First {
    fn new(is_kept: bool, importer: Option<StepRefOwned>) -> Self {
        match importer {
            _ if is_kept => Self::Kept,
            Some(StepRefOwned { module, id }) => Self::With(ReaderId { module: module.into_inner(), reader: id.into_inner() }),
            None => Self::Best,
        }
    }
}

/// A file a person takes in.
struct Import {
    /// The session it is for.
    session: SessionId,
    name: String,
    first: First,
    stage: Stage,
}

enum Stage {
    /// It is opened, and the readers are asked whose it is.
    Opening(Running<Given>),
    /// Several are.
    OpeningMany(Running<Many>),
    File(Box<OfReaders>),
    Text(Box<OfText>),
    Many(Box<OfMany>),
}

/// An import whose window was closed.
enum Left {
    One(Running<Vec<String>>),
    Many(Box<Goes>),
}

/// What imports of a window took in.
#[derive(Debug, Default)]
struct Taken {
    /// The paths of the tables.
    tables: Vec<String>,
    /// How many steps of undo take them back.
    steps: Count<Item, u32>,
}

impl Taken {
    /// The tables of one import, which one step takes back.
    const fn one(tables: Vec<String>) -> Self {
        Self { tables, steps: Count::new(1) }
    }

    fn add(&mut self, more: Self) {
        self.tables.extend(more.tables);
        self.steps = self.steps.saturating_add(more.steps);
    }
}

/// A file that any reader may take in.
struct OfReaders {
    picked: Picked,
    window: FileImportWindow,
    look: Option<Running<Looked>>,
    asking: Option<Asking<Wanted>>,
    import: Option<Running<Vec<String>>>,
    /// The sound that is handed to the session, which reads it as a job.
    sound: Option<Running<Result<OpenedFile, String>>>,
}

/// What the person takes in of a file.
enum Wanted {
    Tables(Box<FileTakeIn>),
    AsItIs(Box<NewImportOwned>),
}

/// A text that the app itself reads as a table.
struct OfText {
    picked: Picked,
    window: ImportWindow,
    preview: Option<Running<ImportPreviewOwned>>,
    asking: Option<Asking<Box<NewImportOwned>>>,
    import: Option<Running<Vec<String>>>,
}

/// What became of a window in a frame.
enum Went {
    On,
    /// Its tables are listed.
    TakenIn(Taken),
    /// The session reads its sound.
    Reads(OpenedFile),
    /// The person closed it.
    Closed,
}

impl DataImports {
    /// No import yet; readers start with `choices`.
    pub(crate) const fn new(choices: ReaderChoices) -> Self {
        Self {
            open: Vec::new(),
            choices,
            left: Vec::new(),
            closed: Vec::new(),
            sounds: Vec::new(),
        }
    }

    /// The sounds taken in since the last call, by the name of the file, each with the job that reads it.
    pub(crate) fn take_sounds(&mut self) -> Vec<(String, OpenedFile)> {
        std::mem::take(&mut self.sounds)
    }

    /// Opens the window for what the person `picked` at the window of `commands`, in the project it shows: one file has a
    /// window of its own, several have one together.
    ///
    /// # Errors
    ///
    /// Why no window opens, in a sentence.
    pub(crate) fn open(&mut self, commands: &Commands, picked: PickedData) -> Result<(), String> {
        let PickedData { files, is_kept, importer } = picked;
        let first = First::new(is_kept, importer);
        let mut opens = Vec::with_capacity(files.len());
        for file in files {
            let name = file.file_name().map(|name| sw_panels::shown_name(&name.to_string_lossy())).unwrap_or_default();
            // taken also where it is refused below: a page would hold its bytes on
            let from = commands
                .picked_file(file)
                .ok_or_else(|| format!("The browser no longer has {name}: pick it again"))?;
            opens.push((name, from));
        }
        if opens.len() == 1
            && let Some((name, from)) = opens.pop()
        {
            return self.open_from(commands, Opens { name, from, first });
        }
        let name = format!("{} files", opens.len());
        let files = opens.into_iter().map(|(_, from)| from).collect();
        self.begin(commands, (name, First::Best), |imports| Stage::OpeningMany(imports.pick_many(files)))
    }

    /// Opens the window for what `opens` names, in the project that the window of `commands` shows.
    ///
    /// # Errors
    ///
    /// As [Self::open].
    pub(crate) fn open_from(&mut self, commands: &Commands, opens: Opens) -> Result<(), String> {
        let Opens { name, from, first } = opens;
        self.begin(commands, (name, first), |imports| Stage::Opening(imports.pick_any(from)))
    }

    /// Opens a window for what is called `name`, at the stage that `stage` begins.
    fn begin(&mut self, commands: &Commands, (name, first): (String, First), stage: impl FnOnce(&Imports) -> Stage) -> Result<(), String> {
        let session = commands.focused();
        if let Some(open) = self.open.iter().find(|open| open.session == session) {
            return Err(format!("One file is taken in at a time: finish the import of {} first", open.name));
        }
        let imports = commands.imports().map_err(|error| error.to_string())?;
        let stage = stage(&imports);
        self.open.push(Import { session, name, first, stage });
        Ok(())
    }

    /// Whether `session` has a window open, or one that opens.
    pub(crate) fn is_open(&self, session: SessionId) -> bool {
        self.open.iter().any(|open| open.session == session)
    }

    /// Whether the person closed the window of `session` in the last [frame](Self::ui).
    pub(crate) fn was_closed(&self, session: SessionId) -> bool {
        self.closed.contains(&session)
    }

    /// A frame of the window of the project shown, and what every import came to. Never waits.
    pub(crate) fn ui(&mut self, ctx: &Context, commands: &Commands) -> Vec<Notice> {
        let shown = commands.focused();
        let mut notices = Vec::new();
        self.closed.clear();
        for mut import in std::mem::take(&mut self.open) {
            if commands.session_info(import.session).is_none() {
                // a table being written ends with its project
                if let Some((name, _import)) = import.leave() {
                    let text = format!("{name} was not taken in: its project was closed meanwhile");
                    notices.push(Notice::new(Tone::Warn, text));
                }
                continue;
            }
            let is_shown = import.session == shown;
            match import.frame((ctx, is_shown), &self.choices) {
                Ok(Went::On) => self.open.push(import),
                Ok(Went::TakenIn(taken)) => {
                    show(ctx, import.session, &taken.tables);
                    notices.extend(taken_in(&import.name, &taken));
                }
                Ok(Went::Reads(opened)) => self.sounds.push((import.name, opened)),
                Ok(Went::Closed) => {
                    self.closed.push(import.session);
                    self.left.extend(import.leave());
                }
                Err(why) => notices.push(Notice::new(Tone::Crit, format!("{} was not opened: {why}", import.name))),
            }
        }
        self.leave_ended(&mut notices);
        if !self.left.is_empty() || self.open.iter().any(Import::is_busy) {
            ctx.request_repaint_after(LOOK_AGAIN);
        }
        notices
    }

    /// Lets the imports without a window go that ended, and tells how.
    fn leave_ended(&mut self, notices: &mut Vec<Notice>) {
        self.left.retain_mut(|(name, import)| {
            let ended = match import {
                Left::One(import) => import.poll().map(|ended| match ended {
                    Ok(tables) => (Taken::one(tables), Vec::new()),
                    Err(error) => (Taken::default(), vec![not_taken(name, &error.to_string())]),
                }),
                Left::Many(goes) => goes.left(),
            };
            let Some((taken, refused)) = ended else { return true };
            notices.extend(taken_in(name, &taken));
            notices.extend(refused.into_iter().map(|why| Notice::new(Tone::Crit, why)));
            false
        });
    }
}

/// Has the Data page of `session` pick the first of `tables`.
pub(crate) fn show(ctx: &Context, session: SessionId, tables: &[String]) {
    let path = tables.first().and_then(|table| MaxLen::new(table.clone()).ok());
    if let Some(path) = path {
        sw_data_ui::show_entry(ctx, session, DataPathOwned(path));
    }
}

/// Tells that tables of the file `name`, or of the files so called, are listed; nothing where there are none.
fn taken_in(name: &str, taken: &Taken) -> Option<Notice> {
    let text = match taken.tables.as_slice() {
        [] => return None,
        [table] => format!("Took {name} in as {}", sw_panels::shown(table)),
        tables => format!("Took {} tables of {name} in", tables.len()),
    };
    // so much does not always fit into one
    let undo = match taken.steps.get() {
        0 | 1 => String::new(),
        steps => format!(", which takes {steps} steps to undo"),
    };
    Some(Notice::new(Tone::Good, format!("{text}{undo}")))
}

impl Import {
    /// Takes what its work came to; draws its window where it is `shown`. An error is why the file did not open.
    fn frame(&mut self, (ctx, shown): (&Context, bool), choices: &ReaderChoices) -> Result<Went, String> {
        if !self.open(choices)? {
            let is_over = shown && opening_ui(ctx, &self.name);
            return Ok(if is_over { Went::Closed } else { Went::On });
        }
        Ok(match &mut self.stage {
            Stage::Opening(_) | Stage::OpeningMany(_) => Went::On,
            Stage::Many(many) => many.frame((ctx, shown), choices),
            Stage::File(file) => file.frame((ctx, shown), choices),
            Stage::Text(text) => text.frame(ctx, shown),
        })
    }

    /// Whether what was picked is open: its window takes the place of the opening once it is. An error is why it did not open.
    fn open(&mut self, choices: &ReaderChoices) -> Result<bool, String> {
        let opened = match &mut self.stage {
            Stage::Opening(opening) => opening.poll(),
            Stage::OpeningMany(opening) => opening.poll().map(|many| many.map(Given::Folder)),
            Stage::File(_) | Stage::Text(_) | Stage::Many(_) => return Ok(true),
        };
        let Some(opened) = opened else { return Ok(false) };
        self.stage = match opened.map_err(|error| error.to_string())? {
            Given::File(picked) => Stage::of(*picked, &self.first, choices),
            Given::Folder(many) => Stage::Many(Box::new(OfMany::new(many, choices))),
        };
        Ok(true)
    }

    /// Whether work of it runs.
    fn is_busy(&self) -> bool {
        match &self.stage {
            Stage::Opening(_) | Stage::OpeningMany(_) => true,
            Stage::Many(many) => many.is_busy(),
            Stage::File(file) => file.look.is_some() || file.asking.is_some() || file.import.is_some() || file.sound.is_some(),
            Stage::Text(text) => text.preview.is_some() || text.asking.is_some() || text.import.is_some(),
        }
    }

    /// Its import, which goes on without the window.
    fn leave(self) -> Option<(String, Left)> {
        let import = match self.stage {
            Stage::Opening(_) | Stage::OpeningMany(_) => None,
            Stage::Many(many) => many.leave().map(|goes| Left::Many(Box::new(goes))),
            Stage::File(file) => file.import.map(Left::One),
            Stage::Text(text) => text.import.map(Left::One),
        };
        import.map(|import| (self.name, import))
    }
}

impl Stage {
    /// The window for what `picked` is, which starts with what `first` says. Its readers start with `choices`.
    fn of(picked: Picked, first: &First, choices: &ReaderChoices) -> Self {
        let is_kept = matches!(first, First::Kept);
        let offered = match first {
            First::With(reader) => picked.offered().clone().preferring(reader),
            First::Best | First::Kept => picked.offered().clone(),
        };
        let source = ImportSource {
            // it is read where it was opened, never by a path again
            from: ImportFromOwned::Text(MaxLen::default()),
            name: picked.file().name().to_owned(),
            size: picked.file().size(),
        };
        if FileImportWindow::is_for(&offered, &sw_imports::csv_reader()) {
            let window = FileImportWindow::new(source, offered).with_settings(&labspec::settings(choices));
            let window = if is_kept { window.kept() } else { window };
            Self::File(Box::new(OfReaders {
                picked,
                window,
                look: None,
                asking: None,
                import: None,
                sound: None,
            }))
        } else {
            let window = ImportWindow::new(source);
            let window = if is_kept { window.kept() } else { window };
            Self::Text(Box::new(OfText { picked, window, preview: None, asking: None, import: None }))
        }
    }
}

/// Says that the file `name` is being opened: a disk far away may take long, or never answer. Whether the person cancels.
fn opening_ui(ctx: &Context, name: &str) -> bool {
    let window = egui::Window::new(format!("Opening {name}")).id(egui::Id::unique("data_import_opening"));
    let shown = window.collapsible(false).resizable(false).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Reading how the file begins");
            ui.button("Cancel").on_hover_text("Leaves the file alone").clicked()
        })
    });
    shown.and_then(|shown| shown.inner).is_some_and(|row| row.inner)
}

/// The answer of `running`, which is over with it.
fn ended<T>(running: &mut Option<Running<T>>) -> Option<Result<T, ImportError>> {
    let came = running.as_mut()?.poll()?;
    *running = None;
    Some(came)
}

/// Keeps `begun` as the import that runs, or gives why there is none.
fn keep<E: core::fmt::Display>(import: &mut Option<Running<Vec<String>>>, begun: Result<Running<Vec<String>>, E>) -> Result<(), String> {
    *import = Some(begun.map_err(|error| error.to_string())?);
    Ok(())
}

/// Asks `running` to stop, where something runs.
fn stop<T>(running: Option<&Running<T>>) {
    if let Some(running) = running {
        running.stop();
    }
}

impl OfReaders {
    fn frame(&mut self, (ctx, shown): (&Context, bool), choices: &ReaderChoices) -> Went {
        self.look_came();
        if let Some(went) = self.taken() {
            return went;
        }
        match Asking::frame_of(&mut self.asking, (ctx, shown), || self.picked.let_fill()) {
            Asked::No => {}
            Asked::Shows => return Went::On,
            Asked::TakeIn(new) => {
                if let Wanted::Tables(new) = &new {
                    labspec::remember(choices, &new.seen, self.window.settings());
                }
                self.take_in(new);
            }
            Asked::Not(why) => self.window.sent(Err(why)),
        }
        if let Some(import) = &self.import {
            self.window.import_went_on(import.done());
        }
        let wish = if shown { self.window.ui(ctx) } else { None };
        wish.map_or(Went::On, |wish| self.follow(wish))
    }

    /// What became of the file once it is taken in, as tables or as a sound. The window shows why it is not.
    fn taken(&mut self) -> Option<Went> {
        let tables = ended(&mut self.import).map(|came| match came {
            Ok(tables) => Ok(Went::TakenIn(Taken::one(tables))),
            Err(error) => Err(error.to_string()),
        });
        let sound = || {
            ended(&mut self.sound).map(|came| match came {
                Ok(opened) => opened.map(Went::Reads),
                Err(error) => Err(error.to_string()),
            })
        };
        match tables.or_else(sound)? {
            Ok(went) => Some(went),
            Err(why) => {
                self.window.sent(Err(why));
                None
            }
        }
    }

    /// Shows what the look at the file came to, or how far it is.
    fn look_came(&mut self) {
        if let Some(looked) = ended(&mut self.look) {
            let refused = looked.as_ref().err().and_then(refused_setting);
            match refused {
                Some(refused) => self.window.refused(refused.group, refused.field, refused.reason),
                None => self.window.looked(looked.map_err(|error| error.to_string())),
            }
        } else if let Some(look) = &self.look {
            self.window.look_went_on(look.done());
        }
    }

    /// Does what the person wants.
    fn follow(&mut self, wish: FileImportWish) -> Went {
        match wish {
            FileImportWish::Look(read_as) => self.look = Some(self.picked.look(read_as)),
            FileImportWish::StopLook => stop(self.look.as_ref()),
            FileImportWish::TakeIn(new) => self.asking = Some(Asking::new(&self.picked, Wanted::Tables(new))),
            FileImportWish::TakeSound(new) => {
                let FileTakeSound { read_as, looked } = *new;
                self.sound = Some(self.picked.take_in_sound(read_as, looked));
            }
            FileImportWish::KeepAsIs(new) => self.asking = Some(Asking::new(&self.picked, Wanted::AsItIs(new))),
            FileImportWish::StopImport if self.asking.take().is_some() => self.window.sent(Err("it was stopped".to_owned())),
            FileImportWish::StopImport => stop(self.import.as_ref()),
            // it has said that the import goes on, which it does once its size is known
            FileImportWish::Close if self.asking.is_some() => {}
            FileImportWish::Close => return Went::Closed,
        }
        Went::On
    }

    fn take_in(&mut self, new: Wanted) {
        let begun = match new {
            Wanted::Tables(new) => keep(&mut self.import, self.picked.take_in(wanted(*new))),
            Wanted::AsItIs(new) => keep(&mut self.import, self.picked.keep(&new)),
        };
        if let Err(why) = begun {
            self.window.sent(Err(why));
        }
    }
}

/// What the person took of the file, as the import has it.
fn wanted(new: FileTakeIn) -> TakeIn {
    let FileTakeIn { seen, parts, note, is_replacing } = new;
    let parts = parts.into_iter().map(|part| Part {
        part: Index::new(u32::from(part.part.get())),
        path: part.path.0.as_str().to_owned(),
        conditions: part.conditions,
    });
    TakeIn { seen, parts: parts.collect(), note, is_replacing }
}

impl OfText {
    fn frame(&mut self, ctx: &Context, shown: bool) -> Went {
        if let Some(preview) = ended(&mut self.preview) {
            self.window.previewed(preview.map_err(|error| error.to_string()));
        }
        match ended(&mut self.import) {
            None => {}
            Some(Ok(tables)) => return Went::TakenIn(Taken::one(tables)),
            Some(Err(error)) => self.window.sent(Err(error.to_string())),
        }
        if self.is_asking(ctx, shown) || !shown {
            return Went::On;
        }
        self.window_ui(ctx)
    }

    /// Follows the question before a file is taken in; whether its card is in front of the window.
    fn is_asking(&mut self, ctx: &Context, shown: bool) -> bool {
        match Asking::frame_of(&mut self.asking, (ctx, shown), || self.picked.let_fill()) {
            Asked::No => {}
            Asked::Shows => return true,
            Asked::TakeIn(new) => {
                if let Err(why) = self.take_in(&new) {
                    self.window.sent(Err(why));
                }
            }
            Asked::Not(why) => self.window.sent(Err(why)),
        }
        false
    }

    /// Draws the window and does what is asked there.
    fn window_ui(&mut self, ctx: &Context) -> Went {
        match self.window.show(ctx) {
            None => {}
            Some(ImportWish::Preview(choices)) => self.preview = Some(self.picked.preview(choices.map(|choices| *choices))),
            Some(ImportWish::TakeIn(new)) => self.asking = Some(Asking::new(&self.picked, new)),
            // TODO(FILE-1): make a track of the times and the columns.
            Some(ImportWish::AsTrack(_)) => self.window.sent(Err(NO_TRACKS.to_owned())),
            // as above: the window has said that the import goes on
            Some(ImportWish::Close) if self.asking.is_some() => {}
            Some(ImportWish::Close) => return Went::Closed,
        }
        Went::On
    }

    fn take_in(&mut self, new: &NewImportOwned) -> Result<(), String> {
        let begun = match &new.becomes {
            ImportAsOwned::Table(choices) => self.picked.take_in_text(choices.clone(), new),
            ImportAsOwned::File => self.picked.keep(new),
            // the window has readers of its own choosing, and asks for none by its id
            ImportAsOwned::By { .. } | ImportAsOwned::Unknown(_) => return Err("This version cannot make that of a file".to_owned()),
        };
        keep(&mut self.import, begun)
    }
}
