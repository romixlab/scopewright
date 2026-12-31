//! What comes into a project's data from outside the app (DATA-1): files dropped on the Data page and what the clipboard holds.
//!
//! One file goes to its import window at once ([crate::data_import]). Several wait on a card, where the person keeps them all as
//! they are, takes tables of all in through one window, looks at one after the other, or leaves them. A folder is one thing: its
//! window has the files in it. A paste is a file too: a text, a picture as a PNG, or the files copied
//! in a file manager.

mod clipboard;
mod keeping;

pub use clipboard::{Clipboard, Pasted};

use crate::data_import::{DataImports, First, LOOK_AGAIN, Opens};
use eframe::egui::Context;
use futures_channel::oneshot::{self, Receiver};
use keeping::Keeping;
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::sw_api_types::SessionId;
use sw_commands::Commands;
use sw_data_ui::{DROPS_MAX, PileAnswer, Weighed, pile_ui};
use sw_imports::{From, Imports, Running, SourceFile, Weighs};
use sw_session_ui::{Notice, PickedData};
use ve_theme::Tone;

/// The name of the work that reads the clipboard, which may wait for the program that filled it.
const PASTE_TASK: &str = "sw-paste";
/// What a pasted text is called where a file has its name.
const PASTED_TEXT: &str = "the pasted text";
/// The name offered for a pasted picture.
const PASTED_PICTURE: &str = "pasted.png";

/// The files on their way into the projects of one window of the app.
pub(crate) struct DataOutside {
    clipboard: Option<Arc<dyn Clipboard>>,
    paste: Option<(SessionId, Receiver<Result<Pasted, String>>)>,
    /// At most one of a session.
    piles: Vec<Pile>,
    keeping: Vec<Keeping>,
}

/// Files dropped together, that wait for the person.
struct Pile {
    session: SessionId,
    imports: Imports,
    files: Vec<PathBuf>,
    /// Their names, in the same order.
    names: Vec<String>,
    weighing: Option<Running<Weighs>>,
    weighed: Weighed,
    /// The person looks at one after the other: the next opens as the window of the last goes.
    is_each: bool,
}

/// The name of the file at `path`, as it is told.
fn name_of(path: &std::path::Path) -> String {
    sw_panels::shown_name(&path.file_name().unwrap_or(path.as_os_str()).to_string_lossy())
}

impl Pile {
    /// Opens the window of its next file, where one is left; why it did not open.
    fn open_next(&mut self, commands: &Commands, imports: &mut DataImports) -> Result<(), String> {
        let Some(path) = self.next() else { return Ok(()) };
        imports.open(commands, PickedData { files: vec![path], is_kept: false, importer: None })
    }

    /// Reads the sizes of its files anew.
    fn weigh(&mut self) {
        self.weighed = Weighed::Yet;
        self.weighing = Some(self.imports.weigh(self.files.iter().cloned().map(on_disk).collect()));
    }

    /// Adds `files` as long as there is room for them; those it does not take.
    fn add(&mut self, files: Vec<PathBuf>) -> Vec<PathBuf> {
        let room = DROPS_MAX.saturating_sub(self.files.len()).min(files.len());
        let mut files = files;
        let left = files.split_off(room);
        self.names.extend(files.iter().map(|file| name_of(file)));
        self.files.extend(files);
        self.weigh();
        left
    }

    /// Its first file, taken off it.
    fn next(&mut self) -> Option<PathBuf> {
        if self.files.is_empty() {
            return None;
        }
        self.names.remove(0);
        let file = self.files.remove(0);
        if !self.files.is_empty() {
            self.weigh();
        }
        Some(file)
    }

    /// Takes its sizes once they are read.
    fn poll(&mut self) {
        if let Some(came) = self.weighing.as_mut().and_then(Running::poll) {
            self.weighing = None;
            self.weighed = came.map_or_else(|error| Weighed::Failed(error.to_string()), Weighed::Is);
        }
    }
}

/// The file at `path` of this PC. A page has none: what is dropped there never comes here.
#[cfg(not(target_arch = "wasm32"))]
const fn on_disk(path: PathBuf) -> From {
    From::Disk(path)
}

/// Nothing, by the name of `path`: a page has no files of this PC.
#[cfg(target_arch = "wasm32")]
fn on_disk(path: PathBuf) -> From {
    From::Held(SourceFile::held(&path.to_string_lossy(), Arc::new([])))
}

impl Default for DataOutside {
    fn default() -> Self {
        Self {
            clipboard: clipboard::own(),
            paste: None,
            piles: Vec::new(),
            keeping: Vec::new(),
        }
    }
}

impl DataOutside {
    /// Reads `clipboard` in place of the system's.
    pub(crate) fn use_clipboard(&mut self, clipboard: Arc<dyn Clipboard>) {
        self.clipboard = Some(clipboard);
    }

    /// Takes the `files` dropped on the page of the project that `commands` shows: one alone opens in its window, several wait on
    /// a card. The answer is why some are not taken, a sentence each.
    pub(crate) fn dropped(&mut self, commands: &Commands, imports: &mut DataImports, mut files: Vec<PathBuf>) -> Vec<String> {
        if files.is_empty() {
            return Vec::new();
        }
        if cfg!(target_arch = "wasm32") {
            let why = "a page reads only a file that is picked: press Import or Keep a file";
            return files.iter().map(|file| not_taken(&name_of(file), why)).collect();
        }
        let session = commands.focused();
        let pile = self.piles.iter().position(|pile| pile.session == session);
        if pile.is_none() && files.len() == 1 && !imports.is_open(session) {
            let opened = files.pop().map_or(Ok(()), |path| {
                imports.open(commands, PickedData { files: vec![path], is_kept: false, importer: None })
            });
            return opened.err().into_iter().collect();
        }
        let mut pile = match pile {
            Some(at) => self.piles.swap_remove(at),
            None => match commands.imports() {
                Ok(imports) => Pile {
                    session,
                    imports,
                    files: Vec::new(),
                    names: Vec::new(),
                    weighing: None,
                    weighed: Weighed::Yet,
                    is_each: false,
                },
                Err(error) => return vec![format!("The files were not taken in: {error}")],
            },
        };
        let left = pile.add(files);
        self.piles.push(pile);
        let why = format!("{DROPS_MAX} files wait already, which is the most");
        left.iter().map(|file| not_taken(&name_of(file), &why)).collect()
    }

    /// Takes in what the clipboard holds: files, else `text` or the text there, else a picture. It is read off the frame.
    ///
    /// # Errors
    ///
    /// Why nothing is pasted, in a sentence.
    pub(crate) fn paste(&mut self, ctx: &Context, commands: &Commands, text: Option<String>) -> Result<(), String> {
        let (answers, answer) = oneshot::channel();
        match self.clipboard.clone() {
            Some(clipboard) => {
                let ctx = ctx.clone();
                let read = move || {
                    // a window gone meanwhile wants no answer
                    answers.send(clipboard.read(text)).ok();
                    ctx.request_repaint();
                };
                let begun = commands.tasks().blocking(PASTE_TASK, Box::new(read));
                begun.map_err(|error| format!("The clipboard was not read: {error}"))?;
            }
            None => {
                let text = text.ok_or("The browser gave the page no text: copy a text or a table, then press Ctrl+V")?;
                answers.send(Ok(Pasted::Text(text))).ok();
            }
        }
        self.paste = Some((commands.focused(), answer));
        Ok(())
    }

    /// A frame of the cards of the project shown, and what came of the files. Never waits; call it after the frame of `imports`.
    pub(crate) fn ui(&mut self, ctx: &Context, commands: &Commands, imports: &mut DataImports) -> Vec<Notice> {
        let mut notices = Vec::new();
        self.poll_paste(commands, imports, &mut notices);
        self.piles.retain(|pile| commands.session_info(pile.session).is_some());
        let shown = commands.focused();
        if let Some(at) = self.piles.iter().position(|pile| pile.session == shown) {
            let pile = self.piles.swap_remove(at);
            self.pile_ui(ctx, (commands, imports), pile, &mut notices);
        }
        self.keeping.retain_mut(|keeping| {
            let is_open = commands.session_info(keeping.session()).is_some();
            let ended = keeping.poll(is_open);
            let goes_on = ended.is_none();
            notices.extend(ended.into_iter().flat_map(|ended| ended.told(ctx)));
            goes_on
        });
        if !self.keeping.is_empty() || self.paste.is_some() || self.piles.iter().any(|pile| pile.weighing.is_some()) {
            ctx.request_repaint_after(LOOK_AGAIN);
        }
        notices
    }

    /// Opens what was pasted, once it is read.
    fn poll_paste(&mut self, commands: &Commands, imports: &mut DataImports, notices: &mut Vec<Notice>) {
        let Some((session, answer)) = &mut self.paste else { return };
        let session = *session;
        let came = match answer.try_recv() {
            Ok(None) => return,
            Ok(Some(came)) => came,
            Err(gone) => Err(gone.to_string()),
        };
        self.paste = None;
        let refused = match came {
            _ if commands.focused() != session => vec!["Nothing was pasted: another project came to the front. Paste again".to_owned()],
            Ok(Pasted::Files(files)) => self.dropped(commands, imports, files),
            Ok(Pasted::Text(text)) => {
                // without a name the window asks for one
                let from = From::Held(SourceFile::held("", text.into_bytes().into()));
                opened(imports, commands, Opens { name: PASTED_TEXT.to_owned(), from, first: First::Best })
            }
            Ok(Pasted::Picture(png)) => {
                let from = From::Held(SourceFile::held(PASTED_PICTURE, png.into()));
                opened(imports, commands, Opens { name: PASTED_PICTURE.to_owned(), from, first: First::Kept })
            }
            Err(why) => vec![format!("Nothing was pasted: {why}")],
        };
        notices.extend(refused.into_iter().map(|why| Notice::new(Tone::Warn, why)));
    }

    /// A frame of `pile`, of the project shown: its card, or its next file where the person looks at each.
    fn pile_ui(&mut self, ctx: &Context, (commands, imports): (&Commands, &mut DataImports), mut pile: Pile, notices: &mut Vec<Notice>) {
        pile.poll();
        // the card comes back where the person closed a window: they may want the others kept, or left out
        pile.is_each &= !imports.was_closed(pile.session);
        if !imports.is_open(pile.session) {
            let answer = if pile.is_each {
                None
            } else {
                pile_ui(ctx, &pile.names, &pile.weighed)
            };
            match answer {
                None => {}
                Some(PileAnswer::Leave) => return,
                Some(PileAnswer::Look) => pile.is_each = true,
                Some(PileAnswer::KeepAll) => return self.keep_all(pile),
                Some(PileAnswer::Together) => return self.together((commands, imports), pile, notices),
            }
            if pile.is_each
                && let Err(why) = pile.open_next(commands, imports)
            {
                notices.push(Notice::new(Tone::Warn, why));
                // the next one opens in the next frame
                ctx.request_repaint();
            }
        }
        if !pile.files.is_empty() {
            self.piles.push(pile);
        }
    }

    /// Opens one window for every file of `pile`.
    fn together(&mut self, (commands, imports): (&Commands, &mut DataImports), pile: Pile, notices: &mut Vec<Notice>) {
        let files = pile.files.clone();
        if let Err(why) = imports.open(commands, PickedData { files, is_kept: false, importer: None }) {
            notices.push(Notice::new(Tone::Warn, why));
            // the card stays with all of them
            self.piles.push(pile);
        }
    }

    /// Keeps every file of `pile` as it is; the card has told where they nearly fill the drive.
    fn keep_all(&mut self, pile: Pile) {
        if matches!(&pile.weighed, Weighed::Is(weighs) if weighs.fills()) {
            pile.imports.let_fill();
        }
        self.keeping.push(Keeping::new(pile.session, pile.imports, pile.files));
    }
}

/// Opens the window of `opens`; why it did not.
fn opened(imports: &mut DataImports, commands: &Commands, opens: Opens) -> Vec<String> {
    imports.open_from(commands, opens).err().into_iter().collect()
}

/// Says why the file `name` was not taken in.
pub(crate) fn not_taken(name: &str, why: &str) -> String {
    format!("{name} was not taken in: {why}")
}
