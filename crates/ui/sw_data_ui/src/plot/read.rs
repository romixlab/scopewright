//! What a plot is drawn of: its tables, and the points read of them.

use super::words;
use crate::open::OpenTable;
use crate::plot::Overlay;
use crate::reading::{Reader, Reading};
use eventfull_dataset::{Columns, RowCount, TableState};
use eventfull_dataset_view::{Across, Plot, PlotData, PlotSpec, Side, Size, Table, ValueRange, ViewError};
use std::sync::Arc;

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
        let tables = std::iter::once(&own).chain(drawn.iter().map(|overlay| &overlay.table));
        let names = tables.enumerate().map(|(place, table)| format!("{place}: {}", &*table.at.path.0)).collect();
        (Self { own, own_legend: own_legend.to_owned(), overlays: drawn, names }, left_out)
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
            None => &self.own_legend,
            Some(under) => &self.overlays.get(under)?.legend,
        };
        Some(sw_panels::shown_name(legend))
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
        self.own_legend == other.own_legend && is_same(&self.overlays, &other.overlays)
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

/// Whether `a` and `b` are the same tables in the same order, called the same.
pub(super) fn is_same(a: &[Overlay], b: &[Overlay]) -> bool {
    let is_one =
        |(a, b): (&Overlay, &Overlay)| a.legend == b.legend && a.table.at == b.table.at && Arc::ptr_eq(&a.table.source, &b.table.source);
    a.len() == b.len() && a.iter().zip(b).all(is_one)
}

/// Why `spec` can't draw a table of the columns `other` beside one of the columns `own`; `None` where it can.
fn misfit(spec: &PlotSpec, own: &Columns, other: &Columns) -> Option<String> {
    if let Err(why) = spec.check(other) {
        return Some(words::said(&why));
    }
    let across = match &spec.across {
        Across::Rows => None,
        Across::Column(name) => Some(name),
    };
    let unit = |columns: &Columns, name: &str| {
        let column = columns.find_number(name).and_then(|at| columns.get(at)).ok()?;
        Some(column.unit.clone())
    };
    for name in across.into_iter().chain(spec.curves.iter().map(|curve| &curve.column)) {
        let (Some(mine), Some(its)) = (unit(own, name), unit(other, name)) else {
            continue;
        };
        if its.factor_to(&mine).is_none() {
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

/// The columns a read is of: what lies across, and each curve's column and side.
type Drawn = (Across, Vec<(String, Side)>);

fn drawn(spec: &PlotSpec) -> Drawn {
    (spec.across.clone(), spec.curves.iter().map(|curve| (curve.column.clone(), curve.side)).collect())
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

/// A plot laid out, with what it was laid out of.
#[derive(Clone)]
pub(super) struct Scene {
    pub(super) tables: Arc<Tables>,
    /// The spec it was laid out for: that of the view, or while other columns are read the one before.
    pub(super) spec: PlotSpec,
    pub(super) plot: Arc<Plot>,
    data: Arc<PlotData>,
}

impl Scene {
    /// Whether it is of the columns of `spec` in `tables`, not of those before.
    pub(super) fn is_of(&self, tables: &Arc<Tables>, spec: &PlotSpec) -> bool {
        Arc::ptr_eq(&self.tables, tables) && drawn(&self.spec) == drawn(spec)
    }
}

/// The reads of a plot. What was read stays in place until the next read has ended: the whole of the columns, and the
/// part a zoom shows.
pub(super) struct Reads {
    reading: Reading<Held>,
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

    /// Takes what a read brought, and asks for what `spec` shows of `tables`, `width` points wide, where that is not
    /// asked for yet. A table that only grew waits for the read that runs.
    pub(super) fn update(&mut self, tables: &Arc<Tables>, spec: &PlotSpec, width: f32) {
        match self.reading.poll() {
            Some(Ok(held)) => {
                self.failed = None;
                if held.asked.range.is_none() {
                    // a part of other columns or tables is of no use any more
                    self.part = self.part.take().filter(|part| part.asked.is_of(&held.asked.tables, &held.asked.drawn));
                    self.whole = Some(held);
                } else {
                    self.part = Some(held);
                }
            }
            Some(Err(why)) => self.failed = Some(words::said(&why)),
            None => {}
        }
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
        let has_it = |held: &&Held| held.asked.is_same_view(&asked) && held.asked.counts == asked.counts;
        if self.whole.iter().chain(&self.part).any(|held| has_it(&held)) {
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
            let data = Arc::new(data.map_err(|why| why.to_string())?);
            Ok(Held { asked, spec, data })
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

    /// `spec` over `tables` laid out in `size`: of what was read for it, or of what was read before under the new axes.
    /// `None` before the first read has ended.
    pub(super) fn scene(&mut self, tables: &Arc<Tables>, spec: &PlotSpec, size: Size) -> Result<Option<Scene>, ViewError> {
        let drawn = drawn(spec);
        let is_of = |held: &&Held| held.asked.is_of(tables, &drawn);
        let part = self.part.as_ref().filter(is_of);
        let whole = self.whole.as_ref().filter(is_of);
        let holds = |held: &&Held| match (held.asked.range, spec.bottom.range) {
            (Some(read), Some(shown)) => read.lo <= shown.lo && shown.hi <= read.hi,
            _ => false,
        };
        let is_shown = |held: &&Held| held.asked.range == spec.bottom.range;
        let fitting = part.filter(is_shown).or_else(|| part.filter(holds)).or(whole).or(part);
        let (held, spec) = match fitting {
            Some(held) => (held, tables.named(spec)),
            // of other columns: as they were drawn, until those asked for are here
            None => match self.whole.as_ref().or(self.part.as_ref()) {
                Some(held) => (held, held.spec.clone()),
                None => return Ok(None),
            },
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
