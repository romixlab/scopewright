//! Many files taken in through one window (DATA-15): the looks, the import and what each file came to.

use super::asking::{Asked, Asking};
use super::{Taken, Went, labspec, wanted};
use crate::data_outside::not_taken;
use eframe::egui::Context;
use sw_import_ui::{FileTakeIn, ManyImportWindow, ManyImportWish, ManyLeftOut, ManySource};
use sw_imports::{ImportError, LeftOut, Looked, Many, Several, refused_setting};
use sw_session_ui::ReaderChoices;
use ww_si::Index;
use ww_si::units::Item;

/// The place of a file among those picked.
type At = Index<Item, u32>;
/// Files to take in, each with what of it.
type Wanted = Vec<(At, FileTakeIn)>;

/// Files that are taken in through one window.
pub(super) struct OfMany {
    many: Many,
    window: ManyImportWindow,
    look: Option<Several<Result<Looked, ImportError>>>,
    asking: Option<Asking<Wanted>>,
    import: Option<Goes>,
    /// What imports of this window took in before.
    taken: Taken,
}

/// An import of many files that runs, with or without its window.
pub(super) struct Goes {
    many: Many,
    import: Several<Result<Vec<String>, String>>,
    /// The files that came to nothing yet.
    waits: Vec<At>,
    taken: Taken,
    /// Why files were not taken in, a sentence each.
    refused: Vec<String>,
}

/// What came of an import since it was asked last.
struct Came {
    files: Vec<(At, Result<(), String>)>,
    ended: Option<Result<(), String>>,
}

impl Goes {
    fn poll(&mut self) -> Came {
        let went = self.import.poll();
        let files = went.files.into_iter().map(|(at, came)| {
            self.waits.retain(|waits| *waits != at);
            (at, came.map(|tables| self.taken.tables.extend(tables)))
        });
        let files = files.collect();
        let ended = went.ended.map(|ended| ended.map_err(|error| error.to_string()));
        if ended.is_some() {
            self.taken.steps = self.import.steps();
        }
        Came { files, ended }
    }

    /// The name of the file at `at`, as it is told.
    fn name(&self, at: At) -> String {
        let file = usize::try_from(at.get()).ok().and_then(|at| self.many.files().get(at));
        file.map(|file| sw_panels::shown_name(&file.name)).unwrap_or_default()
    }

    /// Goes on without its window; once it has ended, what was taken in and why files were not, a sentence each.
    pub(super) fn left(&mut self) -> Option<(Taken, Vec<String>)> {
        let Came { files, ended } = self.poll();
        for (at, came) in files {
            if let Err(why) = came {
                self.refused.push(not_taken(&self.name(at), &why));
            }
        }
        let why = ended?.err().unwrap_or_else(|| "the import ended before it".to_owned());
        for at in std::mem::take(&mut self.waits) {
            self.refused.push(not_taken(&self.name(at), &why));
        }
        Some((std::mem::take(&mut self.taken), std::mem::take(&mut self.refused)))
    }
}

/// What was left out, as the window has it.
fn left_out(left: &LeftOut) -> ManyLeftOut {
    let LeftOut { unknown, others, over, cut } = left.clone();
    ManyLeftOut { unknown, others, over, cut }
}

impl OfMany {
    /// The window for the files `many`, whose readers start with `choices`.
    pub(super) fn new(many: Many, choices: &ReaderChoices) -> Self {
        let sources = many.files().iter().map(|file| ManySource {
            name: file.name.clone(),
            size: file.size,
            offered: file.offered.clone(),
        });
        let window = ManyImportWindow::new(sources.collect(), left_out(many.left_out()));
        Self {
            window: window.with_settings(&labspec::settings(choices)),
            many,
            look: None,
            asking: None,
            import: None,
            taken: Taken::default(),
        }
    }

    /// Whether work of it runs.
    pub(super) const fn is_busy(&self) -> bool {
        self.look.is_some() || self.asking.is_some() || self.import.is_some()
    }

    /// Its import, which goes on without the window.
    pub(super) fn leave(self) -> Option<Goes> {
        self.import
    }

    pub(super) fn frame(&mut self, (ctx, shown): (&Context, bool), choices: &ReaderChoices) -> Went {
        self.look_came();
        self.import_came();
        if self.window.is_done() {
            return Went::TakenIn(std::mem::take(&mut self.taken));
        }
        match Asking::frame_of(&mut self.asking, (ctx, shown), || self.many.let_fill()) {
            Asked::No => {}
            Asked::Shows => return Went::On,
            Asked::TakeIn(files) => self.take_in(files, choices),
            Asked::Not(why) => self.window.sent(Err(why)),
        }
        let wish = if shown { self.window.ui(ctx) } else { None };
        wish.map_or(Went::On, |wish| self.follow(wish))
    }

    /// Shows what the look at each file came to, and how far it is.
    fn look_came(&mut self) {
        let Some(look) = &mut self.look else { return };
        let went = look.poll();
        self.window.look_went_on(look.now(), look.done());
        for (at, looked) in went.files {
            let refused = looked.as_ref().err().and_then(refused_setting);
            match refused {
                Some(refused) => self.window.refused(at, (refused.group, refused.field), refused.reason),
                None => self.window.looked(at, looked.map_err(|error| error.to_string())),
            }
        }
        if let Some(ended) = went.ended {
            self.look = None;
            self.window.look_ended(ended.map_err(|error| error.to_string()));
        }
    }

    /// Shows what the import of each file came to, and how far it is.
    fn import_came(&mut self) {
        let Some(goes) = &mut self.import else { return };
        let Came { files, ended } = goes.poll();
        self.window.import_went_on(goes.import.now(), goes.import.done());
        for (at, came) in files {
            self.window.taken(at, came);
        }
        if let Some(ended) = ended {
            self.taken.add(std::mem::take(&mut goes.taken));
            self.import = None;
            self.window.sent(ended);
        }
    }

    /// Does what the person wants.
    fn follow(&mut self, wish: ManyImportWish) -> Went {
        match wish {
            ManyImportWish::Look(files) => self.look = Some(self.many.look(files)),
            ManyImportWish::StopLook => {
                if let Some(look) = &self.look {
                    look.stop();
                }
            }
            ManyImportWish::TakeIn(files) => self.asking = Some(Asking::of_many(&self.many, files)),
            ManyImportWish::StopImport if self.asking.take().is_some() => self.window.sent(Err("it was stopped".to_owned())),
            ManyImportWish::StopImport => {
                if let Some(goes) = &self.import {
                    goes.import.stop();
                }
            }
            // it has said that the import goes on, which it does once its size is known
            ManyImportWish::Close if self.asking.is_some() => {}
            ManyImportWish::Close => return Went::Closed,
        }
        Went::On
    }

    fn take_in(&mut self, files: Wanted, choices: &ReaderChoices) {
        for (_, file) in &files {
            labspec::remember(choices, &file.seen, self.window.settings());
        }
        let waits = files.iter().map(|(at, _)| *at).collect();
        let files = files.into_iter().map(|(at, file)| (at, wanted(file))).collect();
        match self.many.take_in(files) {
            Ok(import) => {
                self.import = Some(Goes {
                    many: self.many.clone(),
                    import,
                    waits,
                    taken: Taken::default(),
                    refused: Vec::new(),
                });
            }
            Err(error) => self.window.sent(Err(error.to_string())),
        }
    }
}
