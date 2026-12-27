//! Files taken into a project's data in a window (DATA-6, DATA-15): the person picks one, says how it is read and what of it
//! is taken in.
//!
//! The windows are [sw_import_ui]'s and only draw; the work is [sw_imports]'s, on threads. Here one is put to the other. A
//! project has one such window at a time, which shows while the project is in front. What is large, or takes from the room that
//! is kept free, is asked for before it is taken in.

mod asking;

use asking::{Asked, Asking};
use eframe::egui::{self, Context};
use std::time::Duration;
use sw_api::sw_api_types::{DataPathOwned, SessionId};
use sw_api::sw_data_api::{ImportAsOwned, ImportFromOwned, ImportPreviewOwned, NewImportOwned};
use sw_commands::Commands;
use sw_import_ui::{FileImportWindow, FileImportWish, FileTakeIn, ImportSource, ImportWindow, ImportWish};
use sw_imports::{FileBytes as _, From, ImportError, Looked, Part, Picked, Running, TakeIn, refused_setting};
use sw_session_ui::{Notice, PickedData};
use ve_theme::Tone;
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// How often work that runs is looked at.
pub(crate) const LOOK_AGAIN: Duration = Duration::from_millis(100);
/// Why a text makes no track.
const NO_TRACKS: &str = "Making a track of a text is not built yet. Take it in as a table";

/// The imports open in one window of the app.
#[derive(Default)]
pub(crate) struct DataImports {
    open: Vec<Import>,
    /// Imports whose window was closed, by the name of the file: only how each ended is told.
    left: Vec<(String, Running<Vec<String>>)>,
    /// The sessions whose window the person closed in the last frame.
    closed: Vec<SessionId>,
}

/// A file whose window is to open.
pub(crate) struct Opens {
    /// What it is called in what is told of it.
    pub(crate) name: String,
    pub(crate) from: From,
    /// The person wants it kept as it is.
    pub(crate) is_kept: bool,
}

/// A file a person takes in.
struct Import {
    /// The session it is for.
    session: SessionId,
    name: String,
    /// The person wants it kept as it is.
    is_kept: bool,
    stage: Stage,
}

enum Stage {
    /// It is opened, and the readers are asked whose it is.
    Opening(Running<Picked>),
    File(Box<OfReaders>),
    Text(Box<OfText>),
}

/// A file that any reader may take in.
struct OfReaders {
    picked: Picked,
    window: FileImportWindow,
    look: Option<Running<Looked>>,
    asking: Option<Asking<Wanted>>,
    import: Option<Running<Vec<String>>>,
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
    TakenIn(Vec<String>),
    /// The person closed it.
    Closed,
}

impl DataImports {
    /// Opens the window for `file`, picked by the person at the window of `commands`, in the project it shows.
    ///
    /// # Errors
    ///
    /// Why no window opens, in a sentence.
    pub(crate) fn open(&mut self, commands: &Commands, picked: PickedData) -> Result<(), String> {
        let PickedData { path: file, is_kept } = picked;
        let name = file.file_name().map(|name| sw_panels::shown_name(&name.to_string_lossy())).unwrap_or_default();
        // taken also where it is refused below: a page would hold its bytes on
        let from = commands
            .picked_file(file)
            .ok_or_else(|| format!("The browser no longer has {name}: pick it again"))?;
        self.open_from(commands, Opens { name, from, is_kept })
    }

    /// Opens the window for what `opens` names, in the project that the window of `commands` shows.
    ///
    /// # Errors
    ///
    /// As [Self::open].
    pub(crate) fn open_from(&mut self, commands: &Commands, opens: Opens) -> Result<(), String> {
        let session = commands.focused();
        let Opens { name, from, is_kept } = opens;
        if let Some(open) = self.open.iter().find(|open| open.session == session) {
            return Err(format!("One file is taken in at a time: finish the import of {} first", open.name));
        }
        let imports = commands.imports().map_err(|error| error.to_string())?;
        let stage = Stage::Opening(imports.pick(from));
        self.open.push(Import { session, name, is_kept, stage });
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
            match import.frame(ctx, import.session == shown) {
                Ok(Went::On) => self.open.push(import),
                Ok(Went::TakenIn(tables)) => {
                    show(ctx, import.session, &tables);
                    notices.push(taken_in(&import.name, &tables));
                }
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
            let Some(ended) = import.poll() else { return true };
            notices.push(match ended {
                Ok(tables) => taken_in(name, &tables),
                Err(error) => Notice::new(Tone::Crit, format!("{name} was not taken in: {error}")),
            });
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

/// Tells that `tables` of the file `name` are listed.
fn taken_in(name: &str, tables: &[String]) -> Notice {
    let text = match tables {
        [table] => format!("Took {name} in as {}", sw_panels::shown(table)),
        tables => format!("Took {} tables of {name} in", tables.len()),
    };
    Notice::new(Tone::Good, text)
}

impl Import {
    /// Takes what its work came to; draws its window where it is `shown`. An error is why the file did not open.
    fn frame(&mut self, ctx: &Context, shown: bool) -> Result<Went, String> {
        if let Stage::Opening(opening) = &mut self.stage {
            let Some(opened) = opening.poll() else {
                let is_over = shown && opening_ui(ctx, &self.name);
                return Ok(if is_over { Went::Closed } else { Went::On });
            };
            self.stage = Stage::of(opened.map_err(|error| error.to_string())?, self.is_kept);
        }
        Ok(match &mut self.stage {
            Stage::Opening(_) => Went::On,
            Stage::File(file) => file.frame(ctx, shown),
            Stage::Text(text) => text.frame(ctx, shown),
        })
    }

    /// Whether work of it runs.
    fn is_busy(&self) -> bool {
        match &self.stage {
            Stage::Opening(_) => true,
            Stage::File(file) => file.look.is_some() || file.asking.is_some() || file.import.is_some(),
            Stage::Text(text) => text.preview.is_some() || text.asking.is_some() || text.import.is_some(),
        }
    }

    /// Its import, which goes on without the window.
    fn leave(self) -> Option<(String, Running<Vec<String>>)> {
        let import = match self.stage {
            Stage::Opening(_) => None,
            Stage::File(file) => file.import,
            Stage::Text(text) => text.import,
        };
        import.map(|import| (self.name, import))
    }
}

impl Stage {
    /// The window for what `picked` is, which offers first to keep it as it is where it `is_kept`.
    fn of(picked: Picked, is_kept: bool) -> Self {
        let source = ImportSource {
            // it is read where it was opened, never by a path again
            from: ImportFromOwned::Text(MaxLen::default()),
            name: picked.file().name().to_owned(),
            size: picked.file().size(),
        };
        if FileImportWindow::is_for(picked.offered(), &sw_imports::csv_reader()) {
            let window = FileImportWindow::new(source, picked.offered().clone());
            let window = if is_kept { window.kept() } else { window };
            Self::File(Box::new(OfReaders { picked, window, look: None, asking: None, import: None }))
        } else {
            let window = ImportWindow::new(source);
            let window = if is_kept { window.kept() } else { window };
            Self::Text(Box::new(OfText { picked, window, preview: None, asking: None, import: None }))
        }
    }
}

/// Says that the file `name` is being opened: a disk far away may take long, or never answer. Whether the person cancels.
fn opening_ui(ctx: &Context, name: &str) -> bool {
    let window = egui::Window::new(format!("Opening {name}")).id(egui::Id::new("data_import_opening"));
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
    fn frame(&mut self, ctx: &Context, shown: bool) -> Went {
        self.look_came();
        match ended(&mut self.import) {
            Some(Ok(tables)) => return Went::TakenIn(tables),
            Some(Err(error)) => self.window.sent(Err(error.to_string())),
            None => {}
        }
        match Asking::frame_of(&mut self.asking, (ctx, shown), &self.picked) {
            Asked::No => {}
            Asked::Shows => return Went::On,
            Asked::TakeIn(new) => self.take_in(new),
            Asked::Not(why) => self.window.sent(Err(why)),
        }
        if let Some(import) = &self.import {
            self.window.import_went_on(import.done());
        }
        let wish = if shown { self.window.ui(ctx) } else { None };
        wish.map_or(Went::On, |wish| self.follow(wish))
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
            Some(Ok(tables)) => return Went::TakenIn(tables),
            Some(Err(error)) => self.window.sent(Err(error.to_string())),
        }
        if self.is_asking(ctx, shown) || !shown {
            return Went::On;
        }
        self.window_ui(ctx)
    }

    /// Follows the question before a file is taken in; whether its card is in front of the window.
    fn is_asking(&mut self, ctx: &Context, shown: bool) -> bool {
        match Asking::frame_of(&mut self.asking, (ctx, shown), &self.picked) {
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
            ImportAsOwned::Unknown(_) => return Err("This version cannot make that of a file".to_owned()),
        };
        keep(&mut self.import, begun)
    }
}
