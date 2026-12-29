//! What an area the person drew holds, as text: which tiles, and apart from that their values.

use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Item;
use sw_api_types::{Holds, WidgetContextOwned};
use vhrd_report::limits::ROWS_MAX;
use vhrd_report::{Body, Kind, Part};

use crate::Names;

/// The id of the part that names the tiles in the area.
pub const CONTEXT: &str = "context";
/// The id of the part with the recorded values in the area.
pub const VALUES: &str = "values";

/// Most bytes of either part: less than a part of a report may hold.
const TEXT_BYTES_MAX: usize = 200 << 10;

/// The tiles in the area: their kind and title, then how many more were `left_out` of `widgets`. A terminal says its kind
/// alone, for a program in it writes its title.
pub fn context(widgets: &[WidgetContextOwned], left_out: Count<Item, u32>, names: &Names) -> Option<Part> {
    let mut lines: Vec<String> = widgets
        .iter()
        .map(|widget| {
            if is_told(widget) {
                names.replace(&headed(widget))
            } else {
                widget.kind.to_string()
            }
        })
        .collect();
    if left_out.get() > 0 {
        lines.push(format!("{} more widgets were not kept", left_out.get()));
    }
    (!lines.is_empty()).then(|| Part::new(CONTEXT, "What is in the area", Kind::Plain, Body::Lines(cut(lines))))
}

/// The values in the area, as the tiles told them: off until the person switches it on. Nothing of a terminal is in it.
pub fn values(widgets: &[WidgetContextOwned], names: &Names) -> Option<Part> {
    let mut lines = Vec::new();
    for widget in widgets.iter().filter(|widget| is_told(widget)) {
        let told = told(widget);
        if !told.is_empty() {
            lines.push(headed(widget));
            lines.extend(told);
        }
    }
    let lines: Vec<String> = lines.iter().map(|line| names.replace(line)).collect();
    (!lines.is_empty()).then(|| {
        let part = Part::new(VALUES, "Recorded data as text", Kind::Recorded, Body::Lines(cut(lines)));
        Part { on: false, ..part }
    })
}

/// Whether what the widget told may be written. What a later version calls something else counts as a terminal.
fn is_told(widget: &WidgetContextOwned) -> bool {
    match widget.holds {
        Holds::Plain | Holds::Recorded => true,
        Holds::Terminal | Holds::Unknown(_) => false,
    }
}

/// The widget's kind with its title.
fn headed(widget: &WidgetContextOwned) -> String {
    if widget.title.is_empty() {
        widget.kind.to_string()
    } else {
        format!("{}: {}", widget.kind.as_str(), widget.title.as_str())
    }
}

/// The widget's line, its fields and the rows of its table, a line each.
fn told(widget: &WidgetContextOwned) -> Vec<String> {
    let mut lines = Vec::new();
    if !widget.line.is_empty() {
        lines.push(widget.line.to_string());
    }
    lines.extend(widget.fields.iter().map(|field| format!("{}: {}", field.name.as_str(), field.value.as_str())));
    if let Some(cells) = &widget.cells {
        lines.push(cells.columns.iter().map(|name| name.as_str()).collect::<Vec<_>>().join("\t"));
        for row in cells.rows.iter() {
            lines.push(row.cells.iter().map(|cell| cell.as_str()).collect::<Vec<_>>().join("\t"));
        }
        if cells.rows_left_out.get() > 0 {
            lines.push(format!("{} more rows were not kept", cells.rows_left_out.get()));
        }
    }
    lines
}

/// The first lines that fit a part, and a line that says how many did not.
fn cut(mut lines: Vec<String>) -> Vec<String> {
    // one row is kept for the line that says how many are missing
    let rows_max = if lines.len() > ROWS_MAX { ROWS_MAX - 1 } else { ROWS_MAX };
    let mut taken = 0;
    let fits = lines
        .iter()
        .take(rows_max)
        .take_while(|line| {
            taken += line.len() + 1;
            taken <= TEXT_BYTES_MAX
        })
        .count();
    let left_out = lines.len() - fits;
    if left_out > 0 {
        lines.truncate(fits);
        lines.push(format!("{left_out} more lines did not fit"));
    }
    lines
}
