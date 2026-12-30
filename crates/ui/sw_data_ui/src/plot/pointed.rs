//! The row under the pointer, one for the rows and the plot of a table: pointing at it in one lights it in the other.

use egui::{Context, Id};
use eventfull_dataset::RowIndex;
use sw_across::Across;
use sw_api::sw_api_types::DataRefOwned;

/// Which row the pointer is on: whoever said so, the table, the row. There is one pointer, so there is one at most.
#[derive(Default)]
struct Pointed(Option<(Id, DataRefOwned, RowIndex)>);

/// The row of the table at `at` that the pointer is on, in whichever tile; `ctx`'s window is drawn again when it changes.
pub fn pointed_row(ctx: &Context, at: &DataRefOwned) -> Option<RowIndex> {
    Across::of(ctx).show(ctx, |Pointed(now): &mut Pointed| {
        let now = now.as_ref().filter(|(_, table, _)| table == at);
        now.map(|(_, _, row)| *row)
    })
}

/// Says that the pointer is on `row` of the table at `at` in the tile `by`. Every tile that points at rows calls it each
/// frame; `None` takes back only what the same tile said, so a tile without the pointer changes nothing.
pub fn point_at_row(ctx: &Context, by: Id, at: &DataRefOwned, row: Option<RowIndex>) {
    let across = Across::of(ctx);
    let is_new = across.with(|Pointed(now): &mut Pointed| match (&*now, row) {
        (Some((who, table, held)), Some(row)) => *who != by || table != at || *held != row,
        (None, Some(_)) => true,
        (Some((who, ..)), None) => *who == by,
        (None, None) => false,
    });
    if is_new {
        across.change(|Pointed(now): &mut Pointed| *now = row.map(|row| (by, at.clone(), row)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned};
    use ww_api::prelude::MaxLen;

    fn at(path: &str) -> DataRefOwned {
        let path = DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"));
        DataRefOwned { place: DataPlaceOwned::Project, path }
    }

    #[test]
    fn a_tile_takes_back_only_what_it_said() {
        let ctx = Context::default();
        let (rows, plot) = (Id::unique("rows"), Id::unique("plot"));
        point_at_row(&ctx, rows, &at("data/sweep"), Some(RowIndex::new(7)));
        point_at_row(&ctx, plot, &at("data/sweep"), None);
        assert_eq!(pointed_row(&ctx, &at("data/sweep")), Some(RowIndex::new(7)));
        assert_eq!(pointed_row(&ctx, &at("data/other")), None);
        point_at_row(&ctx, plot, &at("data/sweep"), Some(RowIndex::new(9)));
        point_at_row(&ctx, rows, &at("data/sweep"), None);
        assert_eq!(pointed_row(&ctx, &at("data/sweep")), Some(RowIndex::new(9)));
        point_at_row(&ctx, plot, &at("data/sweep"), None);
        assert_eq!(pointed_row(&ctx, &at("data/sweep")), None);
    }
}
