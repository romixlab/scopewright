//! What a plot is drawn of: its tables, and the points read of them.

use super::words;
use crate::open::OpenTable;
use crate::plot::Overlay;
use crate::reading::{Reader, Reading};
use eventfull_dataset::{Columns, RowCount, TableState, Unit};
use eventfull_dataset_view::{Across, Plot, PlotData, PlotSpec, Side, Size, Table, ValueRange, ViewError};
use std::sync::Arc;
use sw_plot_curves::Laid;

/// The most tables drawn under a plot's own, as many as a kept plot has room for.
const OVERLAYS_MAX: usize = sw_api::sw_data_api::OVERLAYS_MAX;
/// A plot is read for a width in steps of so many points: a window made a little wider needs no read.
const WIDTH_STEP: u32 = 128;
/// The widest a plot is read for, in points.
const WIDTH_MAX: u32 = 4096;

/// The tables of a plot: its own, and those under it that can be drawn so.
pub(super) struct Tables {
    pub(super) own: OpenTable,
    /// What the legend calls the own one, where there are others.
    own_legend: String,
    overlays: Vec<Overlay>,
    /// What the tables are called where they are read: no two are the same.
    names: Vec<String>,
    /// What each curve is, where a curve is of another table or away from its values.
    pub(super) laid: Option<Laid>,
}

impl Tables {
    /// `own`, with those of `overlays` that `spec` can draw beside it; and in words, those it can't.
    pub(super) fn new(own: OpenTable, own_legend: &str, overlays: &[Overlay], spec: Option<&PlotSpec>) -> (Self, Vec<String>) {
        let mut drawn = Vec::new();
        let mut left_out = Vec::new();
        for (place, overlay) in overlays.iter().enumerate() {
            let fault = if place < OVERLAYS_MAX {
                let columns = |table: &OpenTable| table.source.columns().clone();
                spec.and_then(|spec| misfit(spec, &columns(&own), &columns(&overlay.table)))
            } else {
                Some(format!("a plot draws {OVERLAYS_MAX} tables under its own at most"))
            };
            match fault {
                None => drawn.push(overlay.clone()),
                Some(why) => left_out.push(format!("{} is not drawn: {why}.", sw_panels::shown_name(&overlay.legend))),
            }
        }
        let tables = Self { own_legend: own_legend.to_owned(), ..Self::of(own, drawn, None) };
        (tables, left_out)
    }

    /// `own` over `overlays`, which can be drawn beside it.
    pub(super) fn of(own: OpenTable, overlays: Vec<Overlay>, laid: Option<Laid>) -> Self {
        let tables = std::iter::once(&own).chain(overlays.iter().map(|overlay| &overlay.table));
        let names = tables.enumerate().map(|(place, table)| format!("{place}: {}", &*table.at.path.0)).collect();
        Self { own, own_legend: String::new(), overlays, names, laid }
    }

    /// The tables, the own one first.
    pub(super) fn all(&self) -> impl Iterator<Item = &OpenTable> {
        std::iter::once(&self.own).chain(self.overlays.iter().map(|overlay| &overlay.table))
    }

    /// The table `at`, 0 the own one.
    pub(super) fn get(&self, at: usize) -> Option<&OpenTable> {
        self.all().nth(at)
    }

    /// What the legend calls the table `at`; `None` where it is alone.
    pub(super) fn legend(&self, at: usize) -> Option<String> {
        if self.overlays.is_empty() {
            return None;
        }
        let legend = match at.checked_sub(1) {
            None if self.laid.is_some() => return None,
            None => &self.own_legend,
            Some(under) => &self.overlays.get(under)?.legend,
        };
        Some(sw_panels::shown_name(legend))
    }

    /// What the curve `curve` of the table `table` is called beside the others of `spec`.
    pub(super) fn curve_name(&self, spec: &PlotSpec, table: usize, curve: usize) -> String {
        if let Some(laid) = self.laid.as_ref().and_then(|laid| laid.curves.get(curve)) {
            return sw_panels::shown_name(&laid.lift.name(&laid.key, &laid.unit));
        }
        let column = spec.curves.get(curve).map(|curve| sw_panels::shown_name(&curve.column)).unwrap_or_default();
        match self.legend(table) {
            None => column,
            Some(legend) if spec.curves.len() == 1 => legend,
            Some(legend) => format!("{legend}, {column}"),
        }
    }

    /// The tables as a read takes them.
    pub(super) fn views(&self) -> Vec<Table<'_>> {
        let named = self.names.iter().zip(self.all());
        named.map(|(name, table)| Table { name, source: &*table.source }).collect()
    }

    /// `spec` with the names of the tables under the own one.
    pub(super) fn named(&self, spec: &PlotSpec) -> PlotSpec {
        PlotSpec {
            overlay: self.names.iter().skip(1).cloned().collect(),
            ..spec.clone()
        }
    }

    /// Whether these draw the same as `other`: each table the same one, called the same.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        self.is_laid_as(other).unwrap_or_else(|| {
            is_one(&self.own, &other.own) && self.own_legend == other.own_legend && is_same(&self.overlays, &other.overlays)
        })
    }

    /// Whether a table of these still grows.
    pub(super) fn is_growing(&self) -> bool {
        self.all().any(|table| table.source.state() == TableState::Growing)
    }

    /// How many rows each has now.
    fn counts(&self) -> Vec<RowCount> {
        self.all().map(|table| table.source.row_count()).collect()
    }
}

/// Whether `a` and `b` are the same table, read from the same source.
pub(super) fn is_one(a: &OpenTable, b: &OpenTable) -> bool {
    a.at == b.at && Arc::ptr_eq(&a.source, &b.source)
}

/// Whether `a` and `b` are the same tables in the same order, called the same.
pub(super) fn is_same(a: &[Overlay], b: &[Overlay]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.legend == b.legend && is_one(&a.table, &b.table))
}

/// Why `spec` can't draw a table of the columns `other` beside one of the columns `own`; `None` where it can.
fn misfit(spec: &PlotSpec, own: &Columns, other: &Columns) -> Option<String> {
    if let Err(why) = spec.check(other) {
        return Some(words::said(&why));
    }
    for (name, mine, its) in units(spec, own, other) {
        if its.factor_to(mine).is_none() {
            let error = ViewError::Units {
                column: name.clone(),
                unit: its.symbol().to_owned(),
                with: mine.symbol().to_owned(),
            };
            return Some(words::said(&error));
        }
    }
    None
}

/// The columns of `spec` that both `own` and `other` have, with their units there.
fn units<'a>(spec: &'a PlotSpec, own: &'a Columns, other: &'a Columns) -> impl Iterator<Item = (&'a String, &'a Unit, &'a Unit)> {
    let across = match &spec.across {
        Across::Rows => None,
        Across::Column(name) => Some(name),
    };
    fn unit<'c>(columns: &'c Columns, name: &str) -> Option<&'c Unit> {
        Some(&columns.get(columns.find_number(name).ok()?).ok()?.unit)
    }
    let names = across.into_iter().chain(spec.curves.iter().map(|curve| &curve.column));
    names.filter_map(move |name| Some((name, unit(own, name)?, unit(other, name)?)))
}

/// Whether a range of `spec` means the same in a table of `own` as in one of `other`.
pub(super) fn has_units_of(spec: &PlotSpec, own: &Columns, other: &Columns) -> bool {
    units(spec, own, other).all(|(_, mine, its)| mine == its)
}

/// The columns a read is of: what lies across, and each curve's column and side.
type Drawn = (Across, Vec<(String, Side)>);

fn drawn(spec: &PlotSpec) -> Drawn {
    (spec.across.clone(), spec.curves.iter().map(|curve| (curve.column.clone(), curve.side)).collect())
}

/// Whether both draw the same columns on the same sides.
pub(super) fn has_same_columns(a: &PlotSpec, b: &PlotSpec) -> bool {
    drawn(a) == drawn(b)
}

/// What a read is asked for.
#[derive(Clone)]
struct Asked {
    tables: Arc<Tables>,
    drawn: Drawn,
    counts: Vec<RowCount>,
    range: Option<ValueRange>,
    width: u32,
}

impl Asked {
    /// Whether both are of the same columns of the same tables.
    fn is_of(&self, tables: &Arc<Tables>, drawn: &Drawn) -> bool {
        Arc::ptr_eq(&self.tables, tables) && self.drawn == *drawn
    }

    /// Whether both are the same but for rows that came since.
    fn is_same_view(&self, other: &Self) -> bool {
        self.is_of(&other.tables, &other.drawn) && self.range == other.range && self.width == other.width
    }
}

/// What was read, and for what.
#[derive(Clone)]
struct Held {
    asked: Asked,
    spec: PlotSpec,
    data: Arc<PlotData>,
}

/// What came of a read.
struct Answer {
    asked: Asked,
    spec: PlotSpec,
    /// The points, or why there are none.
    data: Result<Arc<PlotData>, String>,
}

/// A plot laid out, with what it was laid out of.
#[derive(Clone)]
pub(super) struct Scene {
    pub(super) tables: Arc<Tables>,
    /// The spec it was laid out for: that of the view, or while other columns are read the one before.
    pub(super) spec: PlotSpec,
    pub(super) plot: Arc<Plot>,
    pub(super) data: Arc<PlotData>,
}

impl Scene {
    /// Whether it is of the columns of `spec`, not of those before.
    pub(super) fn has_columns_of(&self, spec: &PlotSpec) -> bool {
        has_same_columns(&self.spec, spec)
    }
}

/// The reads of a plot. What was read stays in place until the next read has ended: the whole of the columns, and the
/// part a zoom shows.
pub(super) struct Reads {
    reading: Reading<Answer>,
    whole: Option<Held>,
    part: Option<Held>,
    asked: Option<Asked>,
    /// Why the last read failed; it is not tried again until something else is asked for.
    pub(super) failed: Option<String>,
    scene: Option<Scene>,
}

impl Reads {
    pub(super) fn new(reader: Reader) -> Self {
        Self {
            reading: Reading::new(reader),
            whole: None,
            part: None,
            asked: None,
            failed: None,
            scene: None,
        }
    }

    /// Takes what a read brought since the last frame.
    pub(super) fn take(&mut self) {
        let Answer { asked, spec, data } = match self.reading.poll() {
            Some(Ok(answer)) => answer,
            Some(Err(why)) => {
                self.failed = Some(words::said(&why));
                return;
            }
            None => return,
        };
        let is_newest = self.asked.as_ref().is_some_and(|newest| newest.is_same_view(&asked));
        // of a choice that was taken back while it was read: it may not push out what is shown again
        if !is_newest && self.asked.as_ref().is_some_and(|newest| self.has(newest)) {
            return;
        }
        let data = match data {
            Ok(data) => data,
            Err(why) => {
                // another read follows one that is not the newest
                if is_newest {
                    self.failed = Some(words::said(&why));
                }
                return;
            }
        };
        self.failed = None;
        let held = Held { asked, spec, data };
        if held.asked.range.is_none() {
            // a part of other columns or tables is of no use any more
            self.part = self.part.take().filter(|part| part.asked.is_of(&held.asked.tables, &held.asked.drawn));
            self.whole = Some(held);
        } else {
            self.part = Some(held);
        }
    }

    /// Whether what `asked` is for is here.
    fn has(&self, asked: &Asked) -> bool {
        let mut held = self.whole.iter().chain(&self.part);
        held.any(|held| held.asked.is_same_view(asked) && held.asked.counts == asked.counts)
    }

    /// Asks for what `spec` shows of `tables`, `width` points wide, where that is not asked for yet. A table that only
    /// grew waits for the read that runs.
    pub(super) fn update(&mut self, tables: &Arc<Tables>, spec: &PlotSpec, width: f32) {
        // a width is a few thousand points, and the cast stops at the ends of a u32
        let width = (width.max(1.0) as u32).div_ceil(WIDTH_STEP).saturating_mul(WIDTH_STEP).min(WIDTH_MAX);
        let asked = Asked {
            tables: Arc::clone(tables),
            drawn: drawn(spec),
            counts: tables.counts(),
            range: spec.bottom.range,
            width,
        };
        if let Some(last) = self.asked.as_ref().filter(|last| last.is_same_view(&asked)) {
            if last.counts == asked.counts || self.reading.is_reading() {
                return;
            }
        }
        self.asked = Some(asked.clone());
        self.failed = None;
        if self.has(&asked) {
            return;
        }
        self.ask(asked, spec);
    }

    fn ask(&mut self, asked: Asked, spec: &PlotSpec) {
        let spec = asked.tables.named(spec);
        // what the columns hold is known where no row came since
        let mut known = self.whole.iter().chain(&self.part);
        let known = known.find(|held| held.asked.is_of(&asked.tables, &asked.drawn) && held.asked.counts == asked.counts);
        let known = known.map(|held| Arc::clone(&held.data));
        self.reading.ask(move || {
            let tables = Arc::clone(&asked.tables);
            let views = tables.views();
            let data = match (asked.range, known) {
                (None, _) => PlotData::read(&views, &spec, asked.width),
                (Some(range), Some(known)) => known.zoomed(&views, &spec, range, asked.width),
                (Some(range), None) => PlotData::read_range(&views, &spec, range, asked.width),
            };
            let data = data.map(Arc::new).map_err(|why| why.to_string());
            Ok(Answer { asked, spec, data })
        });
    }

    /// Asks again for what failed.
    pub(super) fn again(&mut self) {
        self.failed = None;
        self.asked = None;
    }

    /// Whether what is shown may be older than what was asked for.
    pub(super) fn is_reading(&self) -> bool {
        self.reading.is_reading()
    }

    /// The tables and the spec of what [Self::scene] shows for `spec` over `tables`: those before while these are not
    /// read. `None` before the first read has ended.
    pub(super) fn shown(&self, tables: &Arc<Tables>, spec: &PlotSpec) -> Option<(Arc<Tables>, PlotSpec)> {
        let (held, spec) = self.fitting(tables, spec)?;
        Some((Arc::clone(&held.asked.tables), spec))
    }

    /// What of the reads fits `spec` over `tables` best, and the spec to lay it out by.
    fn fitting(&self, tables: &Arc<Tables>, spec: &PlotSpec) -> Option<(&Held, PlotSpec)> {
        let drawn = drawn(spec);
        // the same columns of the tables before stand under the new axes too
        let held = self.best(spec, |asked| asked.is_of(tables, &drawn));
        if let Some(held) = held.or_else(|| self.best(spec, |asked| asked.drawn == drawn)) {
            return Some((held, held.asked.tables.named(spec)));
        }
        // of other columns: as they were drawn, until those asked for are here
        let held = self.whole.as_ref().or(self.part.as_ref())?;
        Some((held, held.spec.clone()))
    }

    /// Of the reads that `is_it` takes, the one that shows the range of `spec` best.
    fn best(&self, spec: &PlotSpec, is_it: impl Fn(&Asked) -> bool) -> Option<&Held> {
        let part = self.part.as_ref().filter(|held| is_it(&held.asked));
        let whole = self.whole.as_ref().filter(|held| is_it(&held.asked));
        let holds = |held: &&Held| match (held.asked.range, spec.bottom.range) {
            (Some(read), Some(shown)) => read.lo <= shown.lo && shown.hi <= read.hi,
            (read, shown) => read == shown,
        };
        part.filter(holds).or(whole).or(part)
    }

    /// `spec` over `tables` laid out in `size`: of what was read for it, or of what was read before under the new axes.
    /// `None` before the first read has ended.
    pub(super) fn scene(&mut self, tables: &Arc<Tables>, spec: &PlotSpec, size: Size) -> Result<Option<Scene>, ViewError> {
        let Some((held, spec)) = self.fitting(tables, spec) else {
            return Ok(None);
        };
        let is_laid = |scene: &&Scene| Arc::ptr_eq(&scene.data, &held.data) && scene.plot.size == size && scene.spec == spec;
        if let Some(scene) = self.scene.as_ref().filter(is_laid) {
            return Ok(Some(scene.clone()));
        }
        let plot = Arc::new(Plot::layout(&held.data, &spec, size)?);
        let scene = Scene {
            tables: Arc::clone(&held.asked.tables),
            spec,
            plot,
            data: Arc::clone(&held.data),
        };
        self.scene = Some(scene.clone());
        Ok(Some(scene))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_dataset::{ColumnIndex, Conditions, DatasetError, MemoryTable, Page, RowIndex, TableSource};
    use std::ops::Range;
    use std::sync::atomic::{AtomicU64, Ordering};
    use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
    use sw_session_host::{HeldTasks, Tasks};
    use ve_basics::calls::im_promise::{Manual, Runtime, Settings, Wake};
    use ww_api::prelude::MaxLen;

    const SIZE: Size = Size { width: 400.0, height: 200.0 };

    /// The first rows of the sweep; more come as the test says.
    struct Grows {
        sweep: MemoryTable,
        rows: AtomicU64,
    }

    impl TableSource for Grows {
        fn columns(&self) -> &Columns {
            self.sweep.columns()
        }

        fn conditions(&self) -> &Conditions {
            self.sweep.conditions()
        }

        fn row_count(&self) -> RowCount {
            RowCount::new(self.rows.load(Ordering::Relaxed))
        }

        fn rows(&self, columns: &[ColumnIndex], rows: Range<RowIndex>) -> Result<Page, DatasetError> {
            let end = RowIndex::new(rows.end.get().min(self.row_count().get()));
            self.sweep.rows(columns, rows.start.min(end)..end)
        }

        fn state(&self) -> TableState {
            TableState::Growing
        }
    }

    struct Bench {
        source: Arc<Grows>,
        tables: Arc<Tables>,
        spec: PlotSpec,
        reads: Reads,
        manual: Manual,
        held: Arc<HeldTasks>,
    }

    fn bench(rows: u64) -> Bench {
        let source = Arc::new(Grows { sweep: MemoryTable::sweep(), rows: AtomicU64::new(rows) });
        let path = DataPathOwned(MaxLen::new("data/sweep".to_owned()).expect("a short path"));
        let at = DataRefOwned { place: DataPlaceOwned::Project, path };
        let table = OpenTable::new(at, Arc::clone(&source) as Arc<dyn TableSource>);
        let spec = PlotSpec::first(source.columns()).expect("the sweep has columns to plot");
        let (tables, left_out) = Tables::new(table, "", &[], Some(&spec));
        assert!(left_out.is_empty());
        let held = Arc::new(HeldTasks::new("sw-data-read", Arc::new(sw_session_host::Threads)));
        let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
        let reads = Reads::new(Reader::new(runtime, Arc::clone(&held) as Arc<dyn Tasks>));
        Bench { source, tables: Arc::new(tables), spec, reads, manual, held }
    }

    impl Bench {
        /// What a frame does.
        fn frame(&mut self) -> Option<Scene> {
            self.reads.take();
            self.reads.update(&self.tables, &self.spec, 400.0);
            self.reads.scene(&self.tables, &self.spec, SIZE).expect("there is room")
        }

        /// Lets the read that runs end.
        fn end(&self) {
            self.manual.settle();
            futures_lite::future::block_on(self.held.take().expect("a read runs"));
            self.manual.settle();
        }
    }

    /// The greatest row drawn.
    fn last(scene: &Scene) -> Option<u64> {
        scene
            .plot
            .curves
            .iter()
            .flat_map(|curve| curve.strokes.iter().flatten())
            .map(|point| point.row.get())
            .max()
    }

    #[test]
    fn a_table_that_grows_is_read_once_per_read_that_ended() {
        let mut bench = bench(10);
        assert!(bench.frame().is_none(), "nothing is read yet");
        bench.end();
        assert_eq!(last(&bench.frame().expect("it is read")), Some(9));
        for rows in 11..=20 {
            bench.source.rows.store(rows, Ordering::Relaxed);
            assert_eq!(last(&bench.frame().expect("what was read stays")), Some(9));
        }
        bench.end();
        bench.manual.settle();
        assert!(!bench.held.has_held(), "ten rows that came during a read asked for one");
        assert_eq!(last(&bench.frame().expect("it is read")), Some(19));
    }

    #[test]
    fn a_choice_taken_back_while_it_is_read_leaves_the_plot_as_it_was() {
        let mut bench = bench(401);
        bench.frame();
        bench.end();
        let first = bench.spec.clone();
        bench.frame().expect("it is read");
        bench.spec.across = Across::Rows;
        bench.frame();
        bench.spec = first;
        bench.frame();
        bench.end();
        let scene = bench.frame().expect("the first choice is held");
        assert!(scene.has_columns_of(&bench.spec), "the plot is of the columns chosen");
        assert!(!bench.reads.is_reading(), "and nothing is read for it again");
    }

    #[test]
    fn a_zoom_taken_back_while_it_is_read_keeps_the_points_of_the_one_before() {
        let mut bench = bench(401);
        bench.frame();
        bench.end();
        bench.frame();
        let near = Some(ValueRange { lo: 1000.0, hi: 2000.0 });
        bench.spec.bottom.range = near;
        bench.frame();
        bench.end();
        let zoomed = last(&bench.frame().expect("it is read"));
        bench.spec.bottom.range = Some(ValueRange { lo: 5000.0, hi: 6000.0 });
        bench.frame();
        bench.spec.bottom.range = near;
        bench.frame();
        bench.end();
        assert_eq!(last(&bench.frame().expect("it is held")), zoomed);
    }

    #[test]
    fn while_a_zoom_is_read_the_older_points_stand_under_the_new_axis() {
        let mut bench = bench(401);
        bench.frame();
        bench.end();
        let whole = bench.frame().expect("it is read");
        bench.spec.bottom.range = Some(ValueRange { lo: 1000.0, hi: 2000.0 });
        let waiting = bench.frame().expect("the older points are there");
        assert!(bench.reads.is_reading());
        assert_eq!(waiting.plot.bottom.values.range, ValueRange { lo: 1000.0, hi: 2000.0 });
        let place = |scene: &Scene| scene.plot.curves[0].strokes[0].iter().find(|point| point.row.get() == 0).map(|point| point.at.x);
        assert!(place(&waiting) < place(&whole), "the first row moved out to the left");
        bench.end();
        let zoomed = bench.frame().expect("it is read");
        assert!(!bench.reads.is_reading());
        assert!(last(&zoomed) < last(&whole), "only the rows of the range were read");
        bench.spec.bottom.range = None;
        assert_eq!(last(&bench.frame().expect("the whole is still there")), last(&whole));
        assert!(!bench.reads.is_reading(), "a fit reads nothing again");
    }
}
