//! A recipe on many tables, each by itself, and one table with a row for each of them.
//!
//! [sample] holds what the recipe came to on one table, [marks] counts what its steps marked there, [matched] finds the same
//! band in all of them, and [summary] makes the table of it. What a summary was made with is noted as the result of a recipe
//! with one step more: that says how.

mod columns;
mod marks;
mod matched;
mod ratios;
mod sample;
mod summary;
#[cfg(test)]
mod tests;

use crate::data;
use crate::found::{SETTINGS_PART, STEP_BYTES_MAX};
use crate::hand::unused;
use crate::keep::{Goes, NewResult, Written, not_kept, note_result, write};
use crate::lies::Lies;
use crate::ready::Ready;
use crate::run::{Ran, Runs, count_of, rows_of, share};
use crate::saved;
use core::ops::ControlFlow;
use eventfull_dataset::{Conditions, OpenDataset, TableSource as _};
use eventfull_store::Store;
use eventfull_store::project::ENTRY_BYTES_MAX;
use sample::Sample;
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;
use summary::Summary;
use sw_api_types::DataPathOwned;
use sw_data::import::TableSink as _;
use sw_data::tables::{Maker, StoreSink, check_new, data_error};
use sw_data_api::{
    RECIPE_SERIES_GROUP, RECIPE_SERIES_MAX, RecipeMatchingOwned, RecipeSeriesKeptOwned, RecipeSeriesTableOwned, RecipeSeriesWentOwned,
    RecipesErrorOwned,
};
use sw_items::recipe::{RECIPE_STEPS_MAX, RecipeReadOwned, RecipeResultOwned, RecipeStepDoneOwned};
use sw_modules::{StartedBy, Stopping};
use sw_step_tries::{AnswerRoom, Caller, Done, ITEMS_BYTES_MAX, Memory, Room, Tell, said};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count, Index};

/// What the summary calls the step that made it.
const LABEL: &str = "Summary of the tables";
/// What a run says of its work while it writes a result.
const KEEPING: &str = "writing the result";
/// The most that one step of undo lists. The store holds an entry of twice that, so what is only estimated has room.
const LISTING_MAX: Bytes<u64> = Bytes::new((ENTRY_BYTES_MAX / 2) as u64);

/// A recipe to run on many tables.
pub struct NewSeries {
    /// The paths of the tables, in the order of the rows.
    pub tables: Vec<String>,
    /// Where the summary goes.
    pub path: String,
    /// The folder where the result of each table goes; `None` where they are not kept.
    pub results: Option<String>,
    /// Take the place of what lies at any of these paths.
    pub replace: bool,
    /// What lay at [each path](series_paths) as it was let be replaced: anything else stays. `None` where nobody was asked.
    pub seen: Option<Lies>,
    /// The note of the summary.
    pub note: String,
    /// How the same band is found in every table.
    pub matching: RecipeMatchingOwned,
    /// Who makes it.
    pub maker: Maker,
}

/// On what a series runs, and for whom.
pub struct SeriesRuns<'a> {
    /// The project.
    pub store: &'a Arc<Store>,
    /// Who a program is started for.
    pub by: StartedBy,
    /// The memory that all tries share.
    pub memory: &'a Arc<Memory>,
    /// Whose share of it the tables take, one after the other.
    pub caller: Caller,
    /// Whether what is done may still be kept. A stop leaves that as it is; a project that closed does not.
    pub may_keep: &'a dyn Fn() -> bool,
}

/// What a series came to, once it is kept.
#[derive(Debug)]
pub struct SeriesKept {
    /// What is answered of it.
    pub answer: RecipeSeriesKeptOwned,
    /// The paths of all the tables that are new, also those the answer has no room for.
    pub paths: Vec<String>,
}

/// Where the summary at `path` of `tables` goes, and then the result of each in the folder `results`, in their order. A
/// second table of one name gets a number.
#[must_use]
pub fn series_paths<'a>(path: &str, results: Option<&str>, tables: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut paths = vec![path.to_owned()];
    let Some(folder) = results else { return paths };
    let mut names = Vec::new();
    for table in tables {
        let name = unused(table.rsplit('/').next().unwrap_or(table), &names);
        paths.push(format!("{folder}/{name}"));
        names.push(name);
    }
    paths
}

/// `why` no such series can run.
fn refused(why: &str) -> RecipesErrorOwned {
    RecipesErrorOwned::Series { why: said(why) }
}

/// What became of a table.
struct Went {
    table: String,
    /// Where its result goes, and those beside it; none where it is not kept.
    written: Vec<Written>,
    /// Why it has none.
    failed: Option<RecipesErrorOwned>,
}

/// The tables done so far.
#[derive(Default)]
struct Series {
    went: Vec<Went>,
    samples: Vec<Sample>,
    /// What each table was as it was read.
    reads: Vec<RecipeReadOwned>,
    /// The tables that steps referred to.
    references: Vec<RecipeReadOwned>,
    /// The steps of the first table that was done, with their settings and without what they found.
    done: Vec<RecipeStepDoneOwned>,
    /// Paths that no further table gets.
    used: Vec<String>,
}

impl NewSeries {
    /// All its paths, that of the summary first.
    fn paths(&self) -> Vec<String> {
        series_paths(&self.path, self.results.as_deref(), self.tables.iter().map(String::as_str))
    }

    /// Checks that it can run with the recipe `ready` on `store`, before anything does.
    ///
    /// # Errors
    ///
    /// [RecipesErrorOwned::Series] for what no summary can be made of, and the first path that is in use or no table takes.
    pub fn check(&self, store: &Store, ready: &Ready) -> Result<(), RecipesErrorOwned> {
        check_matching(&self.matching)?;
        let tables: BTreeSet<&str> = self.tables.iter().map(String::as_str).collect();
        if tables.is_empty() || tables.len() > RECIPE_SERIES_MAX {
            return Err(refused(&format!("name 1 to {RECIPE_SERIES_MAX} tables to run it on")));
        }
        if tables.len() < self.tables.len() {
            return Err(refused("a table is named twice"));
        }
        if ready.steps.len() >= RECIPE_STEPS_MAX {
            let max = RECIPE_STEPS_MAX - 1;
            return Err(refused(&format!("a recipe with more than {max} steps that are on runs on one table only")));
        }
        let paths = self.paths();
        if paths[1..].contains(&self.path) {
            return Err(refused("the summary has the path of a result: give it another name or folder"));
        }
        if paths.iter().any(|path| tables.contains(path.as_str())) {
            return Err(refused("the summary or a result has the path of a table that the recipe runs on"));
        }
        paths.iter().try_for_each(|path| check_new(store, path, self.replace)).map_err(data)
    }

    /// Runs the recipe `ready` on every table and keeps the summary, and the results where that is asked for, all in one step
    /// of undo unless they are too many for one. `room` tells how much more the disk may take, `tell` hears how far all of it
    /// is, and `stopping` ends it before the next table: what is done by then is kept.
    ///
    /// It takes as long as the steps do: call it on a thread of its own.
    ///
    /// # Errors
    ///
    /// Those of [Self::check], it was stopped before the first table was done, or the summary cannot be kept. A table that
    /// fails is no error: its row says why.
    pub fn run(
        self,
        ready: &Ready,
        runs: &SeriesRuns<'_>,
        room: &(impl Fn() -> Option<Bytes<u64>> + Clone + Send + 'static),
        stopping: &Stopping,
        tell: Tell<'_>,
    ) -> Result<SeriesKept, RecipesErrorOwned> {
        self.check(runs.store, ready)?;
        let paths = self.paths();
        let mut series = Series {
            used: [paths.clone(), self.tables.clone()].concat(),
            ..Series::default()
        };
        let count = count_of(self.tables.len());
        for (at, table) in (0..).map(Index::new).zip(&self.tables) {
            let result = usize::try_from(at.get()).ok().and_then(|at| paths.get(at + 1));
            let tell_all = |own: Done, phase: &'static str| tell(share(at, count, own), phase);
            let one = One { new: &self, ready, runs, table, result };
            if stopping() || one.run(&mut series, room, stopping, &tell_all).is_break() {
                break;
            }
        }
        if series.went.is_empty() || !(runs.may_keep)() {
            return Err(RecipesErrorOwned::Stopped);
        }
        tell(Done::bounded(1_000), KEEPING);
        self.keep(series, ready, runs, room)
    }

    /// Keeps what `series` came to.
    fn keep(
        self,
        mut series: Series,
        ready: &Ready,
        runs: &SeriesRuns<'_>,
        room: &(impl Fn() -> Option<Bytes<u64>> + Clone + Send + 'static),
    ) -> Result<SeriesKept, RecipesErrorOwned> {
        series.leave_out_taken(runs.store);
        let made = summary::summary(&series.samples, &self.matching).map_err(|error| data(data_error(&error)))?;
        let mut maker = self.maker.clone();
        note_result(&mut maker, &self.result(&mut series, ready))?;
        let goes = Goes {
            path: self.path.clone(),
            replace: self.replace,
            seen: self.seen.as_ref().and_then(|seen| seen.mark_of(&self.path)),
        };
        let mut go = || {
            if (runs.may_keep)() {
                ControlFlow::Continue(())
            } else {
                ControlFlow::Break(())
            }
        };
        let note = self.note(&series, &made);
        let written = write(runs.store, &maker, (goes, note), &made.table, room, &mut go)?;
        if go().is_break() {
            return Err(RecipesErrorOwned::Stopped);
        }
        let answer = self.kept(&series, &made);
        let tables: Vec<_> = series.went.into_iter().map(|went| went.written).chain([vec![written]]).collect();
        let paths = tables.iter().flatten().map(|written| written.goes.path.clone()).collect();
        list(tables)?;
        Ok(SeriesKept { answer, paths })
    }

    /// The note of the summary: the one asked for, and what is to know of all of it.
    fn note(&self, series: &Series, made: &Summary) -> String {
        let mut lines = vec![self.note.clone()];
        let (all, done) = (self.tables.len(), series.went.len());
        if done < all {
            lines.push(format!("Stopped after {done} of {all} tables: the others have no row."));
        }
        lines.extend(made.told.iter().cloned());
        lines.retain(|line| !line.is_empty());
        lines.join("\n")
    }

    /// How the summary came to be, as its record tells it.
    fn result(&self, series: &mut Series, ready: &Ready) -> RecipeResultOwned {
        let mut done = core::mem::take(&mut series.done);
        done.push(RecipeStepDoneOwned {
            step: Index::new(u16::try_from(ready.recipe.steps.len()).unwrap_or(u16::MAX)),
            says_label: said(LABEL),
            says_version: said(env!("CARGO_PKG_VERSION")),
            says_settings: MaxLen::new(self.settings()).unwrap_or_default(),
            notes: MaxLen::default(),
            figures: MaxLen::default(),
            bands: MaxLen::default(),
            marks: MaxLen::default(),
            left_out: Count::new(0),
            limits: MaxLen::default(),
            band_pairs: MaxLen::default(),
        });
        let mut reads = core::mem::take(&mut series.reads);
        for read in core::mem::take(&mut series.references) {
            if !reads.contains(&read) {
                reads.push(read);
            }
        }
        RecipeResultOwned {
            recipe: ready.recipe.clone(),
            at: ready.at.clone().and_then(|at| MaxLen::new(at).ok()),
            reads,
            done: MaxLen::new(done).expect("a recipe with room for one step more was asked for"),
        }
    }

    /// What was asked for, as the settings of a step: with it the same can be asked for again. The tables are left out where an
    /// answer has no room for them.
    fn settings(&self) -> String {
        let how = &self.matching;
        let bands: Vec<_> = how.bands.iter().map(|band| json!({ "name": band.name.as_str(), "place": band.place })).collect();
        let mut asked = json!({
            "tables": self.tables,
            "results": self.results,
            "bands": bands,
            "tolerance": how.tolerance,
            "ratios_to": how.ratios_to,
        });
        let text = json!({ RECIPE_SERIES_GROUP: asked }).to_string();
        if AnswerRoom::new(STEP_BYTES_MAX).part(SETTINGS_PART).takes(&text) {
            return text;
        }
        if let Some(asked) = asked.as_object_mut() {
            asked.remove("tables");
        }
        json!({ RECIPE_SERIES_GROUP: asked }).to_string()
    }

    /// What is answered of `series`, whose summary is `made`.
    fn kept(&self, series: &Series, made: &Summary) -> RecipeSeriesKeptOwned {
        let path = |path: &str| MaxLen::new(path.to_owned()).ok().map(DataPathOwned);
        let (mut failed, mut done) = (Vec::new(), Vec::new());
        for (went, has_notes) in series.went.iter().zip(&made.has_notes) {
            let Some(table) = path(&went.table) else { continue };
            match &went.failed {
                Some(why) => {
                    let went = RecipeSeriesWentOwned::Failed { says_why: said(&why.to_string()) };
                    failed.push(RecipeSeriesTableOwned { table, went });
                }
                None => {
                    let result = went.written.first().and_then(|written| path(&written.goes.path));
                    let went = RecipeSeriesWentOwned::Done { result, has_notes: *has_notes };
                    done.push(RecipeSeriesTableOwned { table, went });
                }
            }
        }
        let left = self.tables.iter().skip(series.went.len()).filter_map(|table| path(table));
        let left: Vec<_> = left
            .map(|table| RecipeSeriesTableOwned { table, went: RecipeSeriesWentOwned::NotReached })
            .collect();
        let counts = [&done, &failed, &left].map(|tables| count_of(tables.len()));
        let all: Vec<_> = failed.into_iter().chain(left).chain(done).collect();
        let (tables, tables_left_out) = AnswerRoom::new(ITEMS_BYTES_MAX).first(all.into_iter());
        let [done, failed, not_reached] = counts;
        RecipeSeriesKeptOwned {
            summary: path(&self.path).expect("a table lies there, so it is no longer than a path"),
            is_stopped: not_reached > Count::new(0),
            done,
            failed,
            not_reached,
            tables,
            tables_left_out,
        }
    }
}

/// Refuses a matching that says nothing: a place that is no number, or two bands at one.
fn check_matching(how: &RecipeMatchingOwned) -> Result<(), RecipesErrorOwned> {
    if how.tolerance.is_some_and(|tolerance| !tolerance.is_finite() || tolerance < 0.0) {
        return Err(refused("the tolerance is a number of 0 or more"));
    }
    let mut places: Vec<f64> = how.bands.iter().map(|band| band.place).collect();
    if places.iter().chain(&how.ratios_to).any(|place| !place.is_finite()) {
        return Err(refused("the place of a band is a finite number"));
    }
    let is_name = |name: &str| !name.trim().is_empty() && !name.contains(char::is_control);
    if !how.bands.iter().all(|band| is_name(band.name.as_str())) {
        return Err(refused("each band asked for has a name of one line"));
    }
    places.sort_by(f64::total_cmp);
    if places.windows(2).any(|two| matches!(two, [a, b] if a == b)) {
        return Err(refused("two of the bands asked for are at the same place"));
    }
    Ok(())
}

/// Lists `tables`, those of one result always in one step of undo, and all in as few as the store holds.
fn list(tables: Vec<Vec<Written>>) -> Result<(), RecipesErrorOwned> {
    let mut steps: Vec<Vec<StoreSink>> = Vec::new();
    let mut room = Bytes::new(0);
    for written in tables {
        let sinks: Vec<StoreSink> = written.into_iter().map(|written| written.sink).collect();
        let takes = sinks.iter().map(StoreSink::listing).fold(Bytes::new(0), Bytes::saturating_add);
        if takes <= room
            && let Some(step) = steps.last_mut()
        {
            step.extend(sinks);
            room = room.saturating_sub(takes);
        } else {
            steps.push(sinks);
            room = LISTING_MAX.saturating_sub(takes);
        }
    }
    steps
        .iter_mut()
        .filter(|step| !step.is_empty())
        .try_for_each(|step| StoreSink::list(step))
        .map_err(not_kept)
}

impl Series {
    /// Leaves out the results whose place something else took while the others ran. Their rows say so.
    fn leave_out_taken(&mut self, store: &Store) {
        for (went, sample) in self.went.iter_mut().zip(&mut self.samples) {
            let taken = went.written.iter().find_map(|written| written.goes.is_free(store).err());
            if let Some(why) = taken {
                went.not_kept(sample, why);
            }
        }
    }
}

impl Went {
    /// Its result is not kept for the reason `why`. The numbers in its row stay.
    fn not_kept(&mut self, sample: &mut Sample, why: RecipesErrorOwned) {
        sample.says(format!("Its result is not kept: {why}"));
        self.written = Vec::new();
        self.failed = Some(why);
    }
}

/// One table of a series.
struct One<'a> {
    new: &'a NewSeries,
    ready: &'a Ready,
    runs: &'a SeriesRuns<'a>,
    table: &'a str,
    /// Where its result goes; `None` where it is not kept.
    result: Option<&'a String>,
}

impl One<'_> {
    /// Runs the recipe on the table and adds what it came to to `series`; it breaks off, with nothing added, where it was
    /// stopped.
    fn run(
        &self,
        series: &mut Series,
        room: &(impl Fn() -> Option<Bytes<u64>> + Clone + Send + 'static),
        stopping: &Stopping,
        tell: Tell<'_>,
    ) -> ControlFlow<()> {
        let (conditions, read) = facts(self.runs.store, self.table);
        let mut went = Went { table: self.table.to_owned(), written: Vec::new(), failed: None };
        let memory = Room::new(self.runs.memory, self.runs.caller);
        let runs = Runs {
            store: self.runs.store,
            table: self.table,
            by: self.runs.by,
            room: &memory,
        };
        let sample = match self.ready.run(&runs, stopping, tell) {
            Err(RecipesErrorOwned::Stopped) => return ControlFlow::Break(()),
            Err(why) => {
                series.reads.extend(read);
                let sample = Sample::failed(self.table, conditions, &why);
                went.failed = Some(why);
                sample
            }
            Ok(ran) => {
                let mut sample = Sample::of(self.table, conditions, &ran);
                let (reads, done) = (ran.reads.clone(), without_findings(&ran.done));
                tell(Done::bounded(1_000), KEEPING);
                match self.write(ran, &series.used, room, stopping) {
                    Err(RecipesErrorOwned::Stopped) => return ControlFlow::Break(()),
                    Err(why) => went.not_kept(&mut sample, why),
                    Ok(written) => went.written = written,
                }
                series.used.extend(went.written.iter().map(|written| written.goes.path.clone()));
                let mut reads = reads.into_iter();
                series.reads.extend(reads.next());
                let others: Vec<_> = reads.filter(|read| !series.references.contains(read)).collect();
                series.references.extend(others);
                if series.done.is_empty() {
                    series.done = done;
                }
                sample
            }
        };
        series.went.push(went);
        series.samples.push(sample);
        ControlFlow::Continue(())
    }

    /// Writes the result `ran` where it is kept; nothing of it is listed yet.
    fn write(
        &self,
        ran: Ran,
        used: &[String],
        room: &(impl Fn() -> Option<Bytes<u64>> + Clone + Send + 'static),
        stopping: &Stopping,
    ) -> Result<Vec<Written>, RecipesErrorOwned> {
        let Some(path) = self.result else {
            return Ok(Vec::new());
        };
        let new = NewResult {
            path: path.clone(),
            replace: self.new.replace,
            seen: self.new.seen.clone(),
            note: format!("One of a series: {} has a row for each.", self.new.path),
            maker: self.new.maker.clone(),
        };
        let mut go = || {
            if stopping() {
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        };
        ran.write(self.runs.store, new, used, room, &mut go)
    }
}

/// The steps `done` without what they found.
fn without_findings(done: &[RecipeStepDoneOwned]) -> Vec<RecipeStepDoneOwned> {
    let without = |done: &RecipeStepDoneOwned| RecipeStepDoneOwned {
        step: done.step,
        says_label: done.says_label.clone(),
        says_version: done.says_version.clone(),
        says_settings: done.says_settings.clone(),
        notes: MaxLen::default(),
        figures: MaxLen::default(),
        bands: MaxLen::default(),
        marks: MaxLen::default(),
        left_out: Count::new(0),
        limits: MaxLen::default(),
        band_pairs: MaxLen::default(),
    };
    done.iter().map(without).collect()
}

/// What the table at `path` was measured under and which it is, as far as that can be read.
fn facts(store: &Store, path: &str) -> (Option<Conditions>, Option<RecipeReadOwned>) {
    let Some(value) = store.path_value(path).filter(|value| !saved::is_recipe(value)) else {
        return (None, None);
    };
    let Ok(OpenDataset::Table(table)) = eventfull_dataset::open_version(store, &value) else {
        return (None, None);
    };
    let read = saved::run_of(&value).zip(MaxLen::new(path.to_owned()).ok());
    let read = read.map(|(run, path)| RecipeReadOwned { path, run, rows: rows_of(table.row_count()) });
    (Some(table.conditions().clone()), read)
}
