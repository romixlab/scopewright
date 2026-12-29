//! A file taken into the session through a reader (FILE-2, DATA-15): its run, and the copies of the runs that it widens
//! (FILE-10), are written where nothing shows them, and one entry of the person then shows them all and hides the runs
//! that they replace. One undo takes the whole import off the timeline and one redo brings it back.
//!
//! [Tapes::begin_import] prepares the run and sets its clock where the file starts; the caller writes it, marked with
//! [FileImport::name], while the tapes are free to change; [Tapes::finish_import] shows it on its tape. A [FileImport]
//! dropped before that takes back what was written. A process that ends in the middle leaves runs that nothing shows:
//! [Tapes::take_back_left_over] finds them at the next open and before the next import begins.

use crate::file::{file_run, left};
use crate::items::{Editor, ItemError};
use crate::off::refused;
use crate::run::{Run, RunKind};
use crate::tape_error::TapeError;
use crate::tapes::{Joins, Tapes};
use eventfull_feed_store::StoreRecordings;
use logweaver_marks::Text;
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::eventfull_core::{CallOwned, ClockSpan, EntryRef, FactRef, RunRecordOwned, ShowPutsOwned, TypedItemOwned};
use sw_api_types::{RunId, SessionTime, TapeRun, TrackId};
use sw_capture::eventfull_store::{Aborted, PreparedPut, RunOptions, run_id};
use sw_capture::{Captures, Clock, ClockKey, Tick, TickSpan};
use sw_items::tape::{FILE_NAME_MAX, FileDate};
use ww_api::prelude::MaxLen;

/// What the name of every import of a file begins with, on the runs it writes.
const IMPORT: &str = "scopewright.file.";

/// The names of the imports that write into a store now.
pub(crate) type Running = Arc<Mutex<BTreeSet<String>>>;

/// What the next run of an import is written with.
#[derive(Debug, Clone)]
pub struct ImportRun {
    /// The id it will have.
    pub run: RunId,
    /// Its record.
    pub record: RunRecordOwned,
    /// How the store keeps it.
    pub options: RunOptions,
    /// The clock it counts on, from its first sample.
    pub clock: Clock,
}

/// An import under way. Dropped before [Tapes::finish_import] took it, it takes back what it wrote.
pub struct FileImport {
    captures: Captures,
    name: String,
    running: Running,
    /// The clocks it set on the session's, which go again with it.
    placed: Vec<ClockKey>,
    /// Each run it writes anew, and the clock of the copy, in the order asked.
    copies: Vec<(RunId, ClockKey)>,
    /// The clock of the file's own run.
    clock: ClockKey,
    is_shown: bool,
}

impl core::fmt::Debug for FileImport {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("FileImport").field("name", &self.name).finish_non_exhaustive()
    }
}

/// A run of an import, written whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Arrived {
    /// The run.
    pub run: RunId,
    /// The track that holds what was read.
    pub track: TrackId,
    /// Where that lies on the run's clock.
    pub span: TickSpan,
    /// Whether it shows over its own span alone, a layer over the runs before it (FILE-4), rather than over its whole
    /// track.
    pub layer: bool,
}

/// What an import brought.
#[derive(Debug, Clone, Default)]
pub struct Import<'a> {
    /// The copies of the runs written anew, in the order of [Tapes::import_copy].
    pub copies: &'a [Arrived],
    /// The name of the file.
    pub file: Option<MaxLen<String, FILE_NAME_MAX>>,
    /// What dates the file's run where it stands.
    pub dated: Option<FileDate>,
}

/// What [Tapes::finish_import] put on the timeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    /// The file's run on its tape.
    pub run: TapeRun,
    /// The entry that shows the whole import.
    pub entry: EntryRef,
}

impl FileImport {
    /// What its runs carry: no other import has it.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The store it writes to.
    pub fn captures(&self) -> &Captures {
        &self.captures
    }

    fn take_back(&self) {
        take_back(&self.captures, |name| name == self.name);
        for clock in &self.placed {
            if let Err(error) = self.captures.unplace_file(*clock) {
                left(&error);
            }
        }
    }
}

impl Drop for FileImport {
    fn drop(&mut self) {
        if !self.is_shown {
            self.take_back();
        }
        self.running.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.name);
    }
}

/// Takes back the runs of imports into `captures` that nothing ever showed and whose name `is_of` takes.
fn take_back(captures: &Captures, is_of: impl Fn(&str) -> bool) {
    let store = captures.store();
    let found = StoreRecordings::left_over(store, is_of);
    let taken = found.map_err(|error| error.to_string()).and_then(|runs| {
        // an entry of the store for each: none where nothing is left
        StoreRecordings::take_back(store, &runs).map_err(|error| error.to_string())
    });
    if let Err(error) = taken {
        logweaver_marks::warn!(
            name: "tape.import_left",
            "runs of an import that did not end stay in the store: {error}",
            error: str = Text::format(format_args!("{error}")).as_str()
        );
    }
}

impl Tapes {
    /// Takes back what imports left that a crash cut off, or a copy of the project took along: runs that nothing ever
    /// showed. Those of an import under way stay. A project open to read stays as it is.
    pub fn take_back_left_over(&self) {
        if self.captures().store().is_read_only() {
            return;
        }
        let running = self.running.lock().unwrap_or_else(PoisonError::into_inner).clone();
        take_back(self.captures(), |name| name.starts_with(IMPORT) && !running.contains(name));
    }

    /// Begins the import of a file whose run joins the tape `joins` names, its record holding `source`: what the file says
    /// of itself (FILE-6). The run counts on a clock of its own whose tick 0, where its first sample goes, stands at `at`.
    ///
    /// # Errors
    ///
    /// [TapeError::TooMany] or [TapeError::Full] when there is no room for it, [TapeError::Capture] when the store refuses
    /// the place of its clock, [TapeError::Encode] when its record does not encode.
    pub fn begin_import(
        &mut self,
        joins: &Joins,
        source: Option<TypedItemOwned>,
        at: SessionTime,
    ) -> Result<(FileImport, ImportRun), TapeError> {
        self.room_for(joins)?;
        self.take_back_left_over();
        let nonce = self.take_nonce();
        let clock = self.captures().file_clock(nonce);
        let run = import_run(self.captures(), (nonce, clock), source)?;
        let name = format!("{IMPORT}{:032x}.{nonce:016x}", self.captures().clock().key().0);
        self.captures().place_file(clock, Tick(at.raw())).map_err(TapeError::Capture)?;
        self.running.lock().unwrap_or_else(PoisonError::into_inner).insert(name.clone());
        let import = FileImport {
            captures: self.captures().clone(),
            name,
            running: Arc::clone(&self.running),
            placed: vec![clock],
            copies: Vec::new(),
            clock,
            is_shown: false,
        };
        Ok((import, run))
    }

    /// Has `import` write file run `of` anew (FILE-10), its record holding `source`. The copy counts on the clock of `of`,
    /// so it stands where `of` stands, a move during the writing included; a run of a file opened before its run had a
    /// clock of its own gets one, its tick 0 at `at`.
    ///
    /// # Errors
    ///
    /// [TapeError::Unknown] for a run the session does not hold, [TapeError::Moved] when another project opened since, else
    /// as [Self::begin_import].
    pub fn import_copy(
        &mut self,
        import: &mut FileImport,
        of: RunId,
        (source, at): (Option<TypedItemOwned>, SessionTime),
    ) -> Result<ImportRun, TapeError> {
        self.writes_here(import)?;
        let (_, run) = self.run(of).ok_or(TapeError::Unknown)?;
        let (kind, held) = (run.kind(), run.place().clock);
        let nonce = self.take_nonce();
        let is_own = kind == RunKind::File && self.captures().is_file_clock(held).map_err(refused)?;
        let clock = if is_own { held } else { self.captures().file_clock(nonce) };
        let run = import_run(self.captures(), (nonce, clock), source)?;
        if !is_own {
            self.captures().place_file(clock, Tick(at.raw())).map_err(TapeError::Capture)?;
            import.placed.push(clock);
        }
        import.copies.push((of, clock));
        Ok(run)
    }

    /// Shows what `import` wrote, as one entry of `by`: its run `new` on the tape `joins` names, and each copy in the place
    /// of the run it was made of, which is hidden, and whose name and date it keeps (FILE-10). An undo of the entry brings
    /// all of it back as it was. The current run stays current, and a recording goes on.
    ///
    /// # Errors
    ///
    /// [ItemError::Tape] with [TapeError::Moved] when another project opened since [Self::begin_import],
    /// [TapeError::TooMany] or [TapeError::Full] when there is no room for it, [TapeError::Unknown] when a run to replace
    /// is gone from the session or a copy is missing. [ItemError::Store] when the project refuses. Nothing is shown or
    /// replaced then, and what was written is taken back.
    pub fn finish_import(
        &mut self,
        by: Editor<'_>,
        mut import: FileImport,
        (new, joins, brought): (Arrived, Joins, Import<'_>),
    ) -> Result<Shown, ItemError> {
        self.writes_here(&import).map_err(ItemError::Tape)?;
        let room = self.room_for(&joins).map_err(ItemError::Tape)?;
        let copies = self.copies_of(&import, brought.copies).map_err(ItemError::Tape)?;
        let mut added = file_run(self.captures(), (new.run, import.clock), new.span).map_err(ItemError::Tape)?;
        added.file = brought.file;
        added.dated = brought.dated;
        let clocks = import.copies.iter().map(|(_, clock)| *clock);
        let arrived = brought.copies.iter().zip(clocks).chain([(&new, import.clock)]);
        let show = self.prepared(arrived).map_err(ItemError::Tape)?;
        let old: Vec<RunId> = import.copies.iter().map(|(old, _)| *old).collect();
        let entry = self.edit(by, |model, _| {
            let hide = old.iter().flat_map(|run| puts_of(&model.state, *run)).collect();
            Ok(CallOwned::ShowPuts(ShowPutsOwned { show, hide, items: Vec::new(), paths: Vec::new() }))
        })?;
        import.is_shown = true;
        for (old, copy) in old.into_iter().zip(copies) {
            self.put_in_place_of(old, copy);
        }
        Ok(Shown { run: self.add_run(room, joins, added), entry })
    }

    /// Removes run `run` of a file from its tape and its lane, as an entry of `by` (FILE-4): an undo brings it back. A tape
    /// left without runs goes. A run that is kept in memory alone, until a save takes it, is dropped for good, without an entry.
    ///
    /// # Errors
    ///
    /// [ItemError::Tape] with [TapeError::Unknown] for a run the session does not hold or that no file wrote;
    /// [ItemError::Store] when the project refuses.
    pub fn remove_file_run(&mut self, by: Editor<'_>, run: RunId) -> Result<Option<EntryRef>, ItemError> {
        if !self.run(run).is_some_and(|(_, held)| held.kind() == RunKind::File) {
            return Err(ItemError::Tape(TapeError::Unknown));
        }
        let store = self.captures().store();
        if store.is_unsaved(run) || puts_of(&store.project().state(), run).next().is_none() {
            return self.drop_run(run).map(|()| None).map_err(ItemError::Tape);
        }
        let entry = self.edit(by, |model, _| {
            let hide = puts_of(&model.state, run).collect();
            Ok(CallOwned::ShowPuts(ShowPutsOwned { show: Vec::new(), hide, items: Vec::new(), paths: Vec::new() }))
        })?;
        self.resync();
        Ok(Some(entry))
    }

    fn writes_here(&self, import: &FileImport) -> Result<(), TapeError> {
        let is_here = Arc::ptr_eq(import.captures.store(), self.captures().store());
        is_here.then_some(()).ok_or(TapeError::Moved)
    }

    /// The copies `arrived` of the runs `import` wrote anew, each with the name and the date of the run it replaces.
    fn copies_of(&self, import: &FileImport, arrived: &[Arrived]) -> Result<Vec<Run>, TapeError> {
        if arrived.len() != import.copies.len() {
            return Err(TapeError::Unknown);
        }
        let copy = |((old, clock), copy): (&(RunId, ClockKey), &Arrived)| {
            let (_, held) = self.run(*old).filter(|(_, held)| held.kind() == RunKind::File).ok_or(TapeError::Unknown)?;
            let mut run = file_run(self.captures(), (copy.run, *clock), copy.span)?;
            run.file.clone_from(&held.file);
            run.dated = held.dated;
            Ok(run)
        };
        import.copies.iter().zip(arrived).map(copy).collect()
    }

    /// A withheld put of each of `arrived`, with its clock, each over those before it.
    fn prepared<'a>(&self, arrived: impl Iterator<Item = (&'a Arrived, ClockKey)>) -> Result<Vec<FactRef>, TapeError> {
        let mut made = Vec::new();
        for (arrived, clock) in arrived {
            let put = PreparedPut {
                run: arrived.run,
                tracks: vec![arrived.track],
                range: arrived.layer.then_some(ClockSpan { clock, span: arrived.span }),
                over: made.clone(),
            };
            let put = self.captures().store().prepare_put(self.captures().actor(), put, Aborted::Refuse);
            made.push(put.map_err(refused)?);
        }
        Ok(made)
    }

    /// Puts `copy` where run `old`, hidden now, was on its tape.
    fn put_in_place_of(&mut self, old: RunId, copy: Run) {
        let Some((at, nth)) = self.locate(old) else { return };
        let tape = self.tapes.get_mut(at).expect("located");
        let old = core::mem::replace(tape.runs.get_mut(nth).expect("located"), copy);
        tape.stored = false;
        let shell = tape.shell();
        self.put_off(shell, old);
        self.moved.tapes = true;
    }
}

/// The puts that show `run`.
fn puts_of(state: &sw_api_types::eventfull_core::ProjectState, run: RunId) -> impl Iterator<Item = FactRef> + '_ {
    let all = FactRef { run, ordinal: 0 }..=FactRef { run, ordinal: u64::MAX };
    state.puts.range(all).map(|(put, _)| *put)
}

/// The run that `nonce` tells from the session's others, on the file clock `clock`, its record holding `source`.
fn import_run(captures: &Captures, (nonce, clock): (u64, ClockKey), source: Option<TypedItemOwned>) -> Result<ImportRun, TapeError> {
    let record = sw_capture::record(source);
    record.id_bytes().map_err(TapeError::Encode)?;
    let run = run_id(&record, nonce).expect("its record encodes");
    Ok(ImportRun {
        run,
        record,
        options: captures.run_options(nonce),
        clock: Captures::clock_of_file(clock).map_err(TapeError::Capture)?,
    })
}

#[cfg(test)]
mod tests;
