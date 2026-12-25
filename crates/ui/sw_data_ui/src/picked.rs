//! What is picked in a table, one for all tiles that show it.

use std::ops::Range;
use sw_across::Across;
use sw_api::sw_api_types::DataRefOwned;
use ww_si::Index;
use ww_si::units::{Item, Row};

/// Most tables whose picks are kept; the one changed longest ago goes first.
pub const PICKED_TABLES_MAX: usize = 64;

/// The rows and columns picked in one table, such as rows 3 to 6 by a box in its plot. Its rows and its plot, in
/// whichever window, show and change the same.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Picked {
    /// The rows, 0 the first: stretches in rising order that do not touch.
    rows: Vec<Range<Index<Row, u64>>>,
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

    /// Picks `rows` too; an empty range picks nothing.
    pub fn add_rows(&mut self, rows: Range<Index<Row, u64>>) {
        if rows.start >= rows.end {
            return;
        }
        let from = self.rows.partition_point(|stretch| stretch.end < rows.start);
        let to = self.rows.partition_point(|stretch| stretch.start <= rows.end);
        let joined = self.rows.drain(from..to).fold(rows, |all, one| all.start.min(one.start)..all.end.max(one.end));
        self.rows.insert(from, joined);
    }

    /// Picks no row.
    pub fn clear_rows(&mut self) {
        self.rows.clear();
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
