//! What is picked in a table, one for all tiles that show it.

use std::ops::Range;
use std::sync::Arc;
use sw_across::Across;
use sw_api::sw_api_types::DataRefOwned;
use ww_si::Index;
use ww_si::units::{Item, Row};

/// Most tables whose picks are kept; the one changed longest ago goes first.
pub const PICKED_TABLES_MAX: usize = 64;

/// The rows and columns picked in one table, such as rows 3 to 6 by a box in its plot. Its rows and its plot, in
/// whichever window, show and change the same.
///
/// A clone is cheap however many rows are picked, and so is a comparison with one that did not change: tiles take one
/// each frame.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picked {
    /// The rows, 0 the first: stretches in rising order that do not touch.
    rows: Arc<Vec<Range<Index<Row, u64>>>>,
    /// The columns, 0 the first, in the order they were picked.
    pub columns: Vec<Index<Item, u32>>,
}

/// The picks of the tables, the one changed last at the end.
#[derive(Default)]
struct Tables(Vec<(DataRefOwned, Picked)>);

impl Picked {
    /// What is picked in the table at `at`; `ctx`'s window is drawn again when it changes.
    pub fn of(ctx: &egui::Context, at: &DataRefOwned) -> Self {
        let find = |tables: &mut Tables| tables.0.iter().find(|(table, _)| table == at).map(|(_, picked)| picked.clone());
        Across::of(ctx).show(ctx, find).unwrap_or_default()
    }

    /// Makes this what is picked in the table at `at`, in every window.
    pub fn give(self, ctx: &egui::Context, at: &DataRefOwned) {
        Across::of(ctx).change(|Tables(tables)| {
            tables.retain(|(table, _)| table != at);
            if tables.len() >= PICKED_TABLES_MAX {
                tables.remove(0);
            }
            tables.push((at.clone(), self));
        });
    }

    /// The rows picked: stretches in rising order that do not touch.
    pub fn rows(&self) -> &[Range<Index<Row, u64>>] {
        &self.rows
    }

    /// Whether `row` is picked.
    pub fn has_row(&self, row: Index<Row, u64>) -> bool {
        let after = self.rows.partition_point(|stretch| stretch.end <= row);
        self.rows.get(after).is_some_and(|stretch| stretch.contains(&row))
    }

    /// Picks many stretches too, in any order, such as those of a box: one pass over what is picked, not one each.
    pub fn add_all(&mut self, stretches: impl IntoIterator<Item = Range<Index<Row, u64>>>) {
        let mut all: Vec<_> = stretches.into_iter().filter(|stretch| stretch.start < stretch.end).collect();
        if all.is_empty() {
            return;
        }
        all.extend(self.rows.iter().cloned());
        all.sort_unstable_by_key(|stretch| stretch.start);
        all.dedup_by(|next, before| {
            let joins = next.start <= before.end;
            if joins {
                before.end = before.end.max(next.end);
            }
            joins
        });
        self.rows = Arc::new(all);
    }

    /// Picks `rows` too; an empty range picks nothing.
    pub fn add_rows(&mut self, rows: Range<Index<Row, u64>>) {
        if rows.start >= rows.end {
            return;
        }
        let from = self.rows.partition_point(|stretch| stretch.end < rows.start);
        let to = self.rows.partition_point(|stretch| stretch.start <= rows.end);
        let picked = Arc::make_mut(&mut self.rows);
        let joined = picked.drain(from..to).fold(rows, |all, one| all.start.min(one.start)..all.end.max(one.end));
        picked.insert(from, joined);
    }

    /// Picks no row.
    pub fn clear_rows(&mut self) {
        self.rows = Arc::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned};
    use ww_api::prelude::MaxLen;

    fn rows(from: u64, to: u64) -> Range<Index<Row, u64>> {
        Index::new(from)..Index::new(to)
    }

    fn table(name: &str) -> DataRefOwned {
        let path = DataPathOwned(MaxLen::new(format!("data/{name}")).expect("a short path"));
        DataRefOwned { place: DataPlaceOwned::Project, path }
    }

    #[test]
    fn stretches_that_touch_join() {
        let mut picked = Picked::default();
        for (from, to) in [(10, 12), (2, 4), (20, 22), (4, 5), (7, 7), (11, 20)] {
            picked.add_rows(rows(from, to));
        }
        assert_eq!(picked.rows(), [rows(2, 5), rows(10, 22)]);
        assert!(picked.has_row(Index::new(4)));
        assert!(!picked.has_row(Index::new(5)));
        assert!(picked.has_row(Index::new(21)));
        assert!(!picked.has_row(Index::new(22)));
    }

    #[test]
    fn many_stretches_at_once_pick_what_each_alone_does() {
        let stretches = [(10, 12), (2, 4), (20, 22), (4, 5), (7, 7), (11, 20), (40, 41)];
        let (mut each, mut all) = (Picked::default(), Picked::default());
        for picked in [&mut each, &mut all] {
            picked.add_rows(rows(30, 32));
            picked.add_rows(rows(0, 1));
        }
        stretches.iter().for_each(|&(from, to)| each.add_rows(rows(from, to)));
        all.add_all(stretches.map(|(from, to)| rows(from, to)));
        assert_eq!(all, each);
        assert_eq!(all.rows(), [rows(0, 1), rows(2, 5), rows(10, 22), rows(30, 32), rows(40, 41)]);
    }

    #[test]
    fn a_tile_takes_the_picks_without_a_copy_of_them() {
        let ctx = egui::Context::default();
        let mut picked = Picked::default();
        picked.add_all((0..1_000).map(|row| rows(2 * row, 2 * row + 1)));
        picked.clone().give(&ctx, &table("noise"));
        let (one, other) = (Picked::of(&ctx, &table("noise")), Picked::of(&ctx, &table("noise")));
        assert!(Arc::ptr_eq(&one.rows, &other.rows));

        let mut more = one.clone();
        more.add_rows(rows(5_000, 5_001));
        assert_eq!(one, picked, "a change stays with the tile that made it until it is given");
        assert_ne!(more, one);
    }

    #[test]
    fn every_tile_of_a_table_has_the_same_picks_and_no_other_table_does() {
        let ctx = egui::Context::default();
        let mut picked = Picked::default();
        picked.add_rows(rows(3, 7));
        picked.clone().give(&ctx, &table("efficiency"));
        assert_eq!(Picked::of(&ctx, &table("efficiency")), picked);
        assert_eq!(Picked::of(&ctx, &table("ripple")), Picked::default());
    }

    #[test]
    fn the_picks_changed_longest_ago_go_first() {
        let ctx = egui::Context::default();
        let mut picked = Picked::default();
        picked.add_rows(rows(0, 1));
        for number in 0..=PICKED_TABLES_MAX {
            picked.clone().give(&ctx, &table(&number.to_string()));
        }
        assert_eq!(Picked::of(&ctx, &table("0")), Picked::default());
        assert_eq!(Picked::of(&ctx, &table("1")), picked);
    }
}
