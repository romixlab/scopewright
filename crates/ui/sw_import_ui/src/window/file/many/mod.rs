//! The window of many files (DATA-15): one list, one set of settings for each reader, and the preview of the file picked.

mod choices_ui;
mod differs;
mod entry;
mod groups;
mod list_ui;

use super::super::frame::{Button, Frame};
use super::super::target::Target;
use super::words::{clause, counted, length, sentence};
use super::{FileTakeIn, Stop, added};
use differs::usual;
use egui::Context;
use entry::{Common, Entry, Fault, Import, Look};
use groups::Group;
use std::collections::{BTreeMap, BTreeSet};
use sw_api_types::DataRoot;
use sw_data::import::{Looked, Offered, ReadAs};
use sw_module_form::Groups;
use ww_si::units::Item;
use ww_si::{Bytes, Index, Ppm};

/// One of many files to take in.
#[derive(Debug, Clone)]
pub struct ManySource {
    /// Its name. It comes from outside.
    pub name: String,
    /// How long it is.
    pub size: Bytes<u64>,
    /// Who may read it, or why it was not opened, in a sentence.
    pub offered: Result<Offered, String>,
}

/// What the person gave and is not in the list, by name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ManyLeftOut {
    /// Files of a folder that no reader knows.
    pub unknown: Vec<String>,
    /// What lies in a folder and is no file: the folders below it.
    pub others: Vec<String>,
    /// Files past the most that one import takes.
    pub over: Vec<String>,
    /// Folders with more in them than is looked at.
    pub cut: Vec<String>,
}

/// What the person wants of the app. A file is known by its place among the sources.
#[derive(Debug, Clone, PartialEq)]
pub enum ManyImportWish {
    /// These files are looked at, one after the other. What comes of each goes to [ManyImportWindow::looked] or
    /// [ManyImportWindow::refused], and the end of all to [ManyImportWindow::look_ended], also after a stop.
    Look(Vec<(Index<Item, u32>, ReadAs)>),
    /// The look that runs is stopped.
    StopLook,
    /// Tables of these files are taken in. What comes of each goes to [ManyImportWindow::taken], and the end of all to
    /// [ManyImportWindow::sent].
    TakeIn(Vec<(Index<Item, u32>, FileTakeIn)>),
    /// The import that runs is stopped. The files read by then are taken in.
    StopImport,
    /// The window closes. Nothing more is taken in; an import asked for before goes on.
    Close,
}

/// The look that runs.
#[derive(Debug, Clone, Copy, Default)]
struct Run {
    /// The app was asked to stop it.
    is_stopping: bool,
    /// The settings changed since it began.
    is_old: bool,
    /// The person wants it stopped.
    is_unwanted: bool,
    how_far: HowFar,
}

/// How far work on many files is.
#[derive(Debug, Clone, Copy, Default)]
struct HowFar {
    now: Option<Index<Item, u32>>,
    done: Option<Ppm<u32>>,
}

/// The import of many files, open in a window.
///
/// It calls nothing itself: [ManyImportWindow::ui] answers what the person wants, and the app gives back what came of it.
pub struct ManyImportWindow {
    files: Vec<Entry>,
    groups: Vec<Group>,
    left: ManyLeftOut,
    /// The place of the file that is shown.
    picked: usize,
    /// What holds for all of them: conditions, the note, whether they replace.
    target: Target,
    run: Option<Run>,
    import: Option<(HowFar, Stop)>,
    /// Why the last import was refused; ready to show, without its full stop.
    refused: Option<String>,
    /// How the files differ is to be found again.
    is_to_compare: bool,
    is_changed: bool,
    /// A field holds the keyboard and something was typed into it.
    is_typing: bool,
}

/// The place of a file as the app knows it.
fn index(at: usize) -> Option<Index<Item, u32>> {
    u32::try_from(at).ok().map(Index::new)
}

/// A name for the tables of each file: that a single import offers, with a number where a file before it has it.
fn stems(files: &[ManySource]) -> Vec<String> {
    let mut used = BTreeSet::new();
    let stem = |file: &ManySource| {
        let own = Target::new(&file.name).table_name().trim().to_owned();
        let mut stem = own.clone();
        let mut times = 1_usize;
        // the names of its parts stand for one that has none
        while !own.is_empty() && !used.insert(stem.clone()) {
            times = times.saturating_add(1);
            stem = format!("{own} {times}");
        }
        stem
    };
    files.iter().map(stem).collect()
}

impl ManyImportWindow {
    /// The window of `files`, and of what was `left` out before. Its first frame wishes for a look at all of them, each with
    /// the best reader; those without a best one wait until the person chose.
    pub fn new(files: Vec<ManySource>, left: ManyLeftOut) -> Self {
        let mut groups: Vec<Group> = Vec::new();
        let stems = stems(&files);
        let files = files.into_iter().zip(stems).map(|(file, stem)| {
            let group = Group::of(&mut groups, &file);
            Entry::new(file, stem, group)
        });
        let files: Vec<Entry> = files.collect();
        let mut window = Self {
            picked: files.iter().position(|file| file.off.is_none()).unwrap_or(0),
            files,
            groups,
            left,
            target: Target::new(""),
            run: None,
            import: None,
            refused: None,
            is_to_compare: false,
            is_changed: false,
            is_typing: false,
        };
        window.count_groups();
        window
    }

    /// The window with the settings `own` in the place of those of the readers, by group and field. What a reader does not take
    /// is left out.
    #[must_use]
    pub fn with_settings(mut self, own: &Groups) -> Self {
        self.groups.iter_mut().for_each(|group| group.readers.set_own(own));
        self
    }

    /// What the person set of the readers chosen, by group and field: only what is not the reader's own.
    pub fn settings(&self) -> Vec<&Groups> {
        self.groups.iter().filter_map(|group| group.readers.own()).collect()
    }

    fn file_at(&mut self, at: Index<Item, u32>) -> Option<&mut Entry> {
        self.files.get_mut(usize::try_from(at.get()).ok()?)
    }

    /// Takes what the look found in the file `at`, or why it failed, in a sentence. It is thrown away where the settings
    /// changed since.
    pub fn looked(&mut self, at: Index<Item, u32>, looked: Result<Looked, String>) {
        let Some(file) = self.file_at(at).filter(|file| file.look == Look::Asked) else {
            return;
        };
        match looked {
            Ok(looked) => file.found(looked),
            Err(why) => file.look = Look::Failed(clause(&why)),
        }
        self.is_to_compare = true;
    }

    /// Takes that the reader of the file `at` refused the setting `field` of the group `group`, and `why`.
    pub fn refused(&mut self, at: Index<Item, u32>, (group, field): (&str, &str), why: &str) {
        let Some(file) = self.file_at(at).filter(|file| file.look == Look::Asked) else {
            return;
        };
        file.look = Look::Old;
        let of = file.group;
        if let Some(of) = of.and_then(|of| self.groups.get_mut(of)) {
            of.refuses(group, field, sentence(why));
        }
    }

    /// Takes how far the look is that runs: the file it is at, and the part of all that is done.
    pub const fn look_went_on(&mut self, now: Option<Index<Item, u32>>, done: Option<Ppm<u32>>) {
        if let Some(run) = &mut self.run {
            run.how_far = HowFar { now, done };
        }
    }

    /// Takes that the look is over, for all files: well, or why not.
    pub fn look_ended(&mut self, ended: Result<(), String>) {
        let run = self.run.take().unwrap_or_default();
        let why = ended.err().map_or_else(|| "the look broke off".to_owned(), |why| clause(&why));
        for file in self.files.iter_mut().filter(|file| file.look == Look::Asked) {
            file.look = match (run.is_unwanted, run.is_stopping) {
                (true, _) => Look::Old,
                (false, true) => Look::Due,
                (false, false) => Look::Failed(why.clone()),
            };
        }
    }

    /// Takes how far the import is that was sent: the file it is at, and the part of all that is done.
    pub const fn import_went_on(&mut self, now: Option<Index<Item, u32>>, done: Option<Ppm<u32>>) {
        if let Some((how_far, _)) = &mut self.import {
            *how_far = HowFar { now, done };
        }
    }

    /// Takes that the file `at` is in the project, or why not, in a sentence.
    pub fn taken(&mut self, at: Index<Item, u32>, taken: Result<(), String>) {
        let Some(file) = self.file_at(at) else { return };
        match taken {
            Ok(()) => file.import = Import::Done,
            Err(why) => {
                file.import = Import::Failed(clause(&why));
                // it may be another file by now
                file.look = Look::Due;
            }
        }
    }

    /// Takes the end of the import that was sent, or why it was refused or came to nothing. The files nothing was heard of
    /// were not reached. Where some are left, the window shows which and why, with everything chosen still there.
    pub fn sent(&mut self, ended: Result<(), String>) {
        self.import = None;
        for file in self.files.iter_mut().filter(|file| file.import == Import::Asked) {
            file.import = Import::NotReached;
        }
        // a stop that came too late kept nothing out
        self.refused = ended.err().filter(|_| self.has_left()).map(|why| clause(&why));
    }

    /// Whether every file that was asked for is in the project: the window may go.
    pub fn is_done(&self) -> bool {
        self.import.is_none() && self.refused.is_none() && self.files.iter().any(|file| file.import == Import::Done) && !self.has_left()
    }

    /// Whether a file that was asked for is not in the project.
    fn has_left(&self) -> bool {
        let is_left = |file: &Entry| matches!(file.import, Import::Asked | Import::Failed(_) | Import::NotReached);
        self.files.iter().any(is_left)
    }

    /// A frame of the window over `ctx`; answers what the person wants, at most one thing a frame. Never waits.
    pub fn ui(&mut self, ctx: &Context) -> Option<ManyImportWish> {
        if core::mem::take(&mut self.is_to_compare) {
            self.compare();
        }
        let frame = Frame {
            id: "sw_import_ui.many",
            title: format!("Import {}", counted(length(&self.files), "file")),
            was_typing: self.is_typing,
            is_corrected: self.import.is_none() && (self.is_changed || self.target.is_changed()),
        };
        let framed = frame.show(ctx, self, Self::choices, Self::answers);
        self.is_typing = framed.is_typing;
        let wish = match framed.button {
            Some(Button::TakeIn) => self.take_in(),
            Some(Button::Close) => Some(ManyImportWish::Close),
            None => None,
        };
        wish.or_else(|| self.next_stop()).or_else(|| self.next_look())
    }

    fn next_stop(&mut self) -> Option<ManyImportWish> {
        let (_, stop) = self.import.as_mut().filter(|(_, stop)| *stop == Stop::Due)?;
        *stop = Stop::Asked;
        Some(ManyImportWish::StopImport)
    }

    /// The next look to ask for, once the one before it has ended.
    fn next_look(&mut self) -> Option<ManyImportWish> {
        if let Some(run) = &mut self.run {
            let has_to_stop = (run.is_old || run.is_unwanted) && !run.is_stopping;
            run.is_stopping |= has_to_stop;
            return has_to_stop.then_some(ManyImportWish::StopLook);
        }
        if self.import.is_some() || !self.files.iter().any(|file| file.look == Look::Due) {
            return None;
        }
        let read_as: Vec<Option<ReadAs>> = self.groups.iter_mut().map(Group::read_as).collect();
        let mut asked = Vec::new();
        for (at, file) in self.files.iter_mut().enumerate().filter(|(_, file)| file.look == Look::Due) {
            let read_as = file.group.and_then(|group| read_as.get(group)?.clone());
            match index(at).zip(read_as) {
                Some(one) => {
                    file.look = Look::Asked;
                    asked.push((at == self.picked, one));
                }
                None => file.look = Look::Old,
            }
        }
        // the one that is shown comes first
        asked.sort_by_key(|(is_shown, _)| !is_shown);
        let asked: Vec<_> = asked.into_iter().map(|(_, one)| one).collect();
        if asked.is_empty() {
            return None;
        }
        self.run = Some(Run::default());
        Some(ManyImportWish::Look(asked))
    }

    /// Has the files of the group `of` looked at again; with none, every file that was not looked at.
    fn look_again(&mut self, of: Option<usize>) {
        let is_meant = |file: &&mut Entry| match of {
            Some(_) => file.group == of,
            None => file.group.is_some() && matches!(file.look, Look::Old | Look::Failed(_)),
        };
        for file in self.files.iter_mut().filter(is_meant).filter(|file| file.import != Import::Done) {
            file.look = Look::Due;
        }
        for group in self
            .groups
            .iter_mut()
            .enumerate()
            .filter(|(at, _)| of.is_none_or(|of| of == *at))
            .map(|(_, group)| group)
        {
            group.forget();
        }
        if let Some(run) = &mut self.run {
            (run.is_old, run.is_unwanted) = (true, false);
        }
    }

    /// Stops the look for the person.
    fn stop_look(&mut self) {
        for file in self.files.iter_mut().filter(|file| file.look == Look::Due) {
            file.look = Look::Old;
        }
        if let Some(run) = &mut self.run {
            run.is_unwanted = true;
        }
    }

    /// Finds again how each file differs from the most of its group, and a group from the most of all.
    fn compare(&mut self) {
        let most = self.groups.iter().enumerate().max_by_key(|(at, group)| (group.files, core::cmp::Reverse(*at)));
        let Some((most, reader)) = most.map(|(at, group)| (at, group.readers.label())) else {
            return;
        };
        for group in 0..self.groups.len() {
            let files = self
                .files
                .iter()
                .enumerate()
                .filter(|(_, file)| file.group == Some(group) && file.look == Look::Good);
            let shapes = files.filter_map(|(at, file)| Some((at, file.shape.as_ref()?)));
            let Some((of, shape)) = usual(shapes).map(|(of, shape)| (of, shape.clone())) else {
                continue;
            };
            let name = self.files.get(of).map(|file| file.name.clone()).unwrap_or_default();
            let is_other = (group != most).then(|| {
                let reader = reader.as_deref().unwrap_or("which is not chosen yet");
                format!("It has another reader than most files. Theirs: {reader}")
            });
            for file in self.files.iter_mut().filter(|file| file.group == Some(group)) {
                let own = file.shape.as_ref().and_then(|own| own.differs(&shape, &name));
                file.differs = match (&is_other, own) {
                    (Some(other), Some(own)) => Some(format!("{other}. {own}")),
                    (other, own) => own.or_else(|| other.clone()),
                };
            }
        }
    }

    /// Counts the files of each group, for its heading.
    fn count_groups(&mut self) {
        for (at, group) in self.groups.iter_mut().enumerate() {
            group.files = self.files.iter().filter(|file| file.group == Some(at)).count();
        }
    }

    fn is_looking(&self) -> bool {
        self.run.is_some() || self.files.iter().any(|file| file.look == Look::Due)
    }

    fn common(&self) -> Common {
        let mut names: BTreeMap<String, usize> = BTreeMap::new();
        for name in self.files.iter().flat_map(Entry::names) {
            *names.entry(name.to_owned()).or_default() += 1;
        }
        Common { added: added(&self.target).unwrap_or_default(), names }
    }

    /// What keeps the file at `at` out as it stands.
    fn fault(&self, at: usize, common: &Common) -> Option<Fault> {
        let file = self.files.get(at)?;
        let group = file.group.and_then(|group| self.groups.get(group));
        let of_group = group.filter(|_| file.no_tick().is_none()).and_then(Group::problem);
        of_group.map(Fault::Fix).or_else(|| file.fault(common))
    }

    /// The places of the files that are taken in as all stands.
    fn ready(&self, common: &Common) -> Vec<usize> {
        let wanted = self.files.iter().enumerate().filter(|(_, file)| file.is_wanted());
        wanted.filter(|(at, _)| self.fault(*at, common).is_none()).map(|(at, _)| at).collect()
    }

    /// Why nothing can be taken in now.
    fn off(&self, common: &Common) -> Option<String> {
        if self.import.is_some() {
            return Some("They are being taken in".to_owned());
        }
        if self.is_looking() {
            return Some("The files are being looked at".to_owned());
        }
        if let Some(why) = added(&self.target).err().or_else(|| self.target.note(DataRoot::Data).err()) {
            return Some(why);
        }
        let wanted = self.files.iter().enumerate().filter(|(_, file)| file.is_wanted());
        let mut to_fix = wanted.filter_map(|(at, file)| match self.fault(at, common)? {
            Fault::Fix(why) => Some(format!("{}: {why}, or leave the file out", file.shown_name())),
            Fault::Out(_) => None,
        });
        to_fix
            .next()
            .or_else(|| self.ready(common).is_empty().then(|| "No file that can be taken in is picked".to_owned()))
    }

    fn take_in(&mut self) -> Option<ManyImportWish> {
        match self.wish() {
            Ok(files) => {
                self.refused = None;
                for (at, _) in &files {
                    if let Some(file) = self.file_at(*at) {
                        file.import = Import::Asked;
                    }
                }
                self.import = Some((HowFar::default(), Stop::No));
                Some(ManyImportWish::TakeIn(files))
            }
            Err(why) => {
                self.refused = Some(why);
                None
            }
        }
    }

    fn wish(&mut self) -> Result<Vec<(Index<Item, u32>, FileTakeIn)>, String> {
        let common = self.common();
        if let Some(why) = self.off(&common) {
            return Err(why);
        }
        let read_as: Vec<Option<ReadAs>> = self.groups.iter_mut().map(Group::read_as).collect();
        let note = self.target.note(DataRoot::Data)?;
        let mut files = Vec::new();
        for at in self.ready(&common) {
            let file = self.files.get(at).and_then(|file| Some((file.holds.as_ref()?, file.group?)));
            let (holds, group) = file.ok_or("A file was not looked at")?;
            let read_as = read_as.get(group).cloned().flatten().ok_or("No reader is chosen")?;
            let new = FileTakeIn {
                seen: holds.looked.seen(read_as),
                parts: holds.taken(&common.added)?,
                note: note.as_str().to_owned(),
                is_replacing: self.target.is_replacing(),
            };
            files.push((index(at).ok_or("There are too many files")?, new));
        }
        Ok(files)
    }
}
