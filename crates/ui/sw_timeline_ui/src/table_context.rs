//! What the event table tells of the rows and columns an area covers (AI-37).

use crate::looked::Shows;
use eventfull_table::{EventTableView, TablePath};
use eventfull_view::shape::ShapeKind;
use eventfull_view::table::Column;
use sw_api_types::ww_si::Nanos;
use sw_api_types::{ProposedTime, SessionTime, TimeFrom, TrackRef, WidgetSourceOwned};
use ve_picture::{Cells, Holds, Told, Tool};

/// What the table is, as an area over it names it.
const KIND: &str = "event table";

/// Tells of the table `view`, just drawn in `ui`, of the events of a track called `label`.
pub(crate) fn tell(ui: &egui::Ui, view: &EventTableView, (track, label): (TrackRef, &str)) {
    ve_picture::tell(ui, ui.max_rect(), Holds::Recorded, |region| {
        let (tool, path) = region.path();
        let under = view.under_path(shape_of(tool), &path);
        let start = view.table().and_then(|table| table.head(Column::Start)).map_or("", |head| head.name);
        let shows = Shows {
            source: Some(WidgetSourceOwned::Track(track)),
            time: first_start(&under),
        };
        let told = Told::new(KIND, format!("Table of {label}")).with_value(shows);
        Some(if under.is_empty() {
            told
        } else {
            told.with_line(line(&under)).with_cells(cells(&under, start))
        })
    });
}

/// What the table draws by when the person drew with `tool`.
fn shape_of(tool: Tool) -> ShapeKind {
    match tool {
        Tool::Rectangle => ShapeKind::Rect,
        Tool::Lasso => ShapeKind::Lasso,
        Tool::Stroke => ShapeKind::Stroke,
    }
}

/// How much of the table is `under` the area: "3 rows, 2 columns".
fn line(under: &TablePath) -> String {
    let rows = under.rows.len().saturating_add(under.rows_left_out);
    format!("{}, {}", counted(rows, "row"), counted(under.columns.len(), "column"))
}

/// `count` of what is called `one`.
// spirit-level: allow(exact-units-plain-number) rows or columns, as `one` says
fn counted(count: usize, one: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {one}{plural}")
}

/// The cells `under` the area. Each row begins with its start, which names it, also where the area leaves that column,
/// called `start`, out.
fn cells(under: &TablePath, start: &str) -> Cells {
    let is_timed = under.columns.iter().any(|column| column == start);
    let first = (!is_timed).then_some(start);
    let mut cells = Cells::new(first.into_iter().chain(under.columns.iter().map(String::as_str)));
    for row in &under.rows {
        let time = (!is_timed).then_some(row.time.as_str());
        cells.push(time.into_iter().chain(row.cells.iter().map(String::as_str)));
    }
    cells.leave_out(under.rows_left_out);
    cells
}

/// The earliest start of the rows `under` the area: the table may be sorted by another column.
fn first_start(under: &TablePath) -> Option<ProposedTime> {
    let first = under.rows.iter().map(|row| row.span.start()).min()?;
    let at = SessionTime::new(Nanos::new(first.0));
    Some(ProposedTime { at, from: TimeFrom::Told })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_row_is_told_without_a_plural() {
        assert_eq!(counted(1, "row"), "1 row");
        assert_eq!(counted(0, "row"), "0 rows");
        assert_eq!(counted(3, "column"), "3 columns");
    }

    #[test]
    fn an_area_over_no_row_proposes_no_time() {
        assert_eq!(first_start(&TablePath::default()), None);
    }
}
