//! Where the bars of rows stand beside each other.

use super::read::Scene;
use eventfull_dataset::RowIndex;
use eventfull_dataset_view::{Across, Drawn};
use ve_chart::Bins;
use ww_si::Count;
use ww_si::units::Item;

/// The share of a row's place its bars take.
const SHARE: f64 = 0.8;
/// The least width of a bar that stands beside others, in points.
const OWN_MIN: f64 = 2.0;

/// How the bars of a row stand.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Room {
    /// How many stand beside each other.
    count: Count<Item, u32>,
    /// The curves of a table that are bars, a bit each.
    curves: u64,
    /// Whether each curve is of one table alone, not of all.
    is_once: bool,
    /// Where they are too narrow for that they share one place, this wide in points.
    narrow: Option<u16>,
}

/// One bar in the place of its row, in rows.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Bar {
    half: f64,
    /// From the row's place to the middle of the bar.
    pub(super) shift: f64,
}

impl Room {
    /// The room of `scene`; `None` where no bars stand on rows.
    pub(super) fn of(scene: &Scene) -> Option<Self> {
        if scene.spec.across != Across::Rows {
            return None;
        }
        let is_bars = |curve: &eventfull_dataset_view::CurveSpec| curve.drawn == Drawn::Bars;
        let curves = scene.spec.curves.iter().take(64).enumerate().filter(|(_, curve)| is_bars(curve));
        let curves = curves.fold(0_u64, |all, (at, _)| all | 1 << at);
        let is_once = scene.tables.laid.is_some();
        let tables = if is_once { 1 } else { scene.tables.all().count() };
        let count = curves.count_ones().saturating_mul(u32::try_from(tables).unwrap_or(u32::MAX));
        if count == 0 {
            return None;
        }
        let across = scene.plot.bottom.values;
        let room = (across.px(1.0)? - across.px(0.0)?) * SHARE;
        // a whole number of points, so that a zoom seldom needs another chart
        let narrow = (room / f64::from(count) < OWN_MIN).then(|| room.clamp(1.0, 1000.0).round() as u16);
        Some(Self { count: Count::new(count), curves, is_once, narrow })
    }

    /// The bar of `curve` of `table`.
    pub(super) fn of_curve(self, table: usize, curve: usize) -> Bar {
        if self.narrow.is_some() {
            return Bar { half: SHARE / 2.0, shift: 0.0 };
        }
        let below = 1_u64.checked_shl(u32::try_from(curve).unwrap_or(u32::MAX)).map_or(u64::MAX, |bit| bit - 1);
        let table = if self.is_once { 0 } else { table };
        let before = f64::from((self.curves & below).count_ones()) + table as f64 * f64::from(self.curves.count_ones());
        let count = f64::from(self.count.get());
        let own = SHARE / count;
        Bar { half: own / 2.0, shift: (before + 0.5 - count / 2.0) * own }
    }

    /// How wide a bar is that shares its place with others, in points.
    pub(super) fn stick(self) -> f32 {
        f32::from(self.narrow.unwrap_or(1))
    }

    /// The bars of `heights` at `rows`, an empty place between two; `None` where they are too narrow for that.
    pub(super) fn bins(self, bar: Bar, rows: &[RowIndex], heights: &[f64]) -> Option<Bins> {
        if self.narrow.is_some() || rows.is_empty() {
            return None;
        }
        let middles = rows.iter().map(|row| row.get() as f64 + 1.0 + bar.shift);
        let edges: Vec<f64> = middles.flat_map(|middle| [middle - bar.half, middle + bar.half]).collect();
        let mut all: Vec<f64> = heights.iter().flat_map(|height| [*height, f64::NAN]).collect();
        all.pop();
        Bins::new(edges, all).ok()
    }
}

/// How far to the right of its place a point of `curve` of `table` is drawn, in points: a bar beside others.
pub(super) fn shift(scene: &Scene, table: usize, curve: usize) -> f64 {
    let is_bar = scene.spec.curves.get(curve).is_some_and(|curve| curve.drawn == Drawn::Bars);
    let across = scene.plot.bottom.values;
    let row = || Some(across.px(1.0)? - across.px(0.0)?);
    let bar = Room::of(scene).filter(|_| is_bar).map(|room| room.of_curve(table, curve));
    bar.zip(row()).map_or(0.0, |(bar, row)| bar.shift * row)
}
