//! A file taken in with an importer that a call names by its id (FILE-26): what `data.import` does with
//! [ImportAs::By](sw_data_api::ImportAsOwned::By).
//!
//! No one looks at the file first, so everything it holds is taken in: each of its tables, or its recording onto the timeline.
//! The caller never hands in a program with the network: `sw_step_tries` refuses it before.

use crate::host::{FoundFile, ImportHost, NotBegun};
use crate::job::{Go, Outcome, begin, sink};
use crate::running::{Running, Told, away};
use crate::source::SourceFile;
use core::fmt::Write as _;
use eventfull_dataset::Conditions;
use eventfull_dataset_blocks::conditions as conditions_of;
use eventfull_reader_api::{PartOwned, PartShapeOwned};
use eventfull_store::Store;
use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;
use sw_api_types::ActorId;
use sw_data::import::{FileBytes as _, ImportError, Importer, ReadAs, SinkError};
use sw_data::seen::Mark;
use sw_data::tables::{Place, check_new, conditions};
use sw_data_api::{DataError, NewImportOwned};
use sw_modules::{ReaderModule, StartedBy};
use sw_session_api::{JobId, OpenedFile};
use ww_si::Index;
use ww_si::units::Item;

/// Who reads a file for a call, and how.
pub struct ReadBy {
    /// What runs the reader.
    pub importer: Importer,
    /// The readers in use as the call was judged: one that is given the network since is not started with it.
    pub in_use: Vec<ReaderModule>,
    /// The reader and its settings.
    pub read_as: ReadAs,
}

/// The tables of a file, to take in.
pub struct NewTables {
    store: Arc<Store>,
    file: SourceFile,
    /// Where the only table goes; several go in a folder there.
    place: Place,
    seen: Option<Mark>,
}

impl NewTables {
    /// The tables of `file`, as `new` puts them into `store`.
    ///
    /// # Errors
    ///
    /// A path where no table can lie, or one in use that `new` does not replace; a condition that is refused.
    pub fn of(store: &Arc<Store>, file: SourceFile, new: &NewImportOwned) -> Result<Self, DataError> {
        let path = new.path.0.as_str();
        check_new(store, path, new.replace)?;
        let place = Place {
            path: path.to_owned(),
            conditions: conditions(&new.conditions)?,
            note: new.note.as_str().to_owned(),
            replace: new.replace,
        };
        Ok(Self { store: Arc::clone(store), file, place, seen: None })
    }

    /// The same, for the place of what was `seen` at its path alone.
    #[must_use]
    pub fn held_to(self, seen: Option<Mark>) -> Self {
        Self { seen, ..self }
    }

    /// Reads all of them as `by` says, as long as `go` says so. All are listed in one step, or none is.
    fn read(self, by: ReadBy, (host, actor): (&Arc<dyn ImportHost>, ActorId), go: Go<'_>) -> Outcome {
        let ReadBy { importer, in_use, read_as } = by;
        let importer = importer.started_by(StartedBy::Other);
        let mut file = self.file.clone();
        let looked = importer.look_until(&in_use, &mut file, &read_as, go)?;
        let (parts, mut places) = places(&looked.found.parts, &self.place)?;
        let seen = looked.seen(read_as);
        // it asks for a sink for each part, in the order of `parts`
        let table = |_: &PartOwned| {
            let place = places
                .pop_front()
                .ok_or_else(|| SinkError::Failed("the reader gives a table that was not looked at".into()))?;
            // nobody saw what lies at the paths of several, so those take the place of nothing
            let seen = self.seen.filter(|_| place.replace);
            Ok(sink((host, &self.store), actor, self.file.name(), place).held_to(seen))
        };
        let imported = importer.read(&in_use, &mut file, &seen, &parts, table, go)?;
        Ok(imported.into_iter().map(|table| table.kept.path).collect())
    }
}

/// Which of `parts` are tables, and where each goes: the only one to `at`, several into a folder there, each under its own
/// name.
fn places(parts: &[PartOwned], at: &Place) -> Result<(Vec<Index<Item, u32>>, VecDeque<Place>), ImportError> {
    let refused = |why| ImportError::Sink(SinkError::Refused(why));
    let is_table = |part: &PartOwned| matches!(part.shape, PartShapeOwned::Table { .. });
    let tables = || (0_u32..).zip(parts).filter(|(_, part)| is_table(part));
    let is_only = tables().count() == 1;
    let (mut taken, mut places, mut used) = (Vec::new(), VecDeque::new(), BTreeSet::new());
    for (index, part) in tables() {
        let path = if is_only {
            at.path.clone()
        } else {
            free(&at.path, (index, &part.name), &mut used)
        };
        let own = conditions_of(&part.conditions).map_err(refused)?;
        places.push_back(Place {
            path,
            conditions: over(own, &at.conditions).map_err(refused)?,
            note: at.note.clone(),
            replace: is_only && at.replace,
        });
        taken.push(Index::new(index));
    }
    if taken.is_empty() {
        return Err(ImportError::Sink(SinkError::Failed("the file holds no table that can be taken in".into())));
    }
    Ok((taken, places))
}

/// The path of the table called `name` in the folder `folder`, which no other of `used` has. A name that is none on some system
/// is its place in the file, `index`.
fn free(folder: &str, (index, name): (u32, &str), used: &mut BTreeSet<String>) -> String {
    let own = sw_data::names::check(name.trim());
    let base = own.map_or_else(
        |_| format!("{folder}/table {}", index.saturating_add(1)),
        |name| format!("{folder}/{}", name.as_str()),
    );
    let (mut path, mut times) = (base.clone(), 1_u32);
    while !used.insert(path.clone()) {
        times = times.saturating_add(1);
        path.clone_from(&base);
        write!(path, " {times}").expect("a String takes every text");
    }
    path
}

/// The conditions of the file with those the caller `gives` over them.
fn over(own: Conditions, gives: &Conditions) -> Result<Conditions, eventfull_dataset::DatasetError> {
    gives.iter().try_fold(own, |all, given| all.with(given.clone()))
}

/// Takes the tables of `new` in as a job of `actor`, read as `by` says.
///
/// # Errors
///
/// [NotBegun]; what goes wrong later is in the job.
pub fn import_tables(host: &Arc<dyn ImportHost>, actor: ActorId, by: ReadBy, new: NewTables) -> Result<JobId, NotBegun> {
    let store = Arc::clone(&new.store);
    begin((host, &store), actor, Told::new(), move |host, go| new.read(by, (host, actor), go)).map(|(job, _answer)| job)
}

/// Looks at `file` as `by` says and has the session read the recording in it onto the timeline, for `actor`. The answer is the
/// job that reads it, or why there is none.
pub fn import_recording(host: &Arc<dyn ImportHost>, actor: ActorId, by: ReadBy, file: SourceFile) -> Running<Result<OpenedFile, String>> {
    let (asks, project) = (Arc::clone(host), host.store());
    away(host, actor, move |go| {
        let ReadBy { importer, in_use, read_as } = by;
        let looked = importer.started_by(StartedBy::Other).look_until(&in_use, &mut file.clone(), &read_as, go)?;
        if !Arc::ptr_eq(&asks.store(), &project) {
            return Ok(Err(NotBegun::OtherProject.to_string()));
        }
        Ok(asks.take_sound(actor, FoundFile { file, read_as, looked }))
    })
}
