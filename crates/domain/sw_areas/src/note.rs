//! What a comment on an area keeps of it as text (TL-364): the tile it was drawn on and what lay under it.
//!
//! A terminal, and a widget that does not say what it holds, is named by its kind alone, for a program in it writes
//! both its title and its text. The picture shows it all the same, in the project of the person who drew.

use sw_api_types::eventfull_core::TypeRefOwned;
use sw_api_types::{AreaOwned, Holds, WidgetContextOwned, WidgetSourceOwned, cut_text};
use sw_items::ITEMS_CRATE;
use sw_items::area_note::{AREA_CONTEXT_MAX, AREA_NOTE_PATH, AreaNoteOwned, AreaSourceOwned};

/// Room for the line that says how many others did not fit.
const LEFT_OUT_BYTES_MAX: usize = 64;

/// Whether an item of type `ty` is what a comment on an area is about.
pub(super) fn is_note(ty: &TypeRefOwned) -> bool {
    ty.krate.crate_id == ITEMS_CRATE && ty.path == AREA_NOTE_PATH
}

/// What a comment on `area` keeps of it. The tile is that of the widget in front.
pub(super) fn of(area: &AreaOwned) -> AreaNoteOwned {
    let front = area.widgets.iter().find(|widget| widget.tile.is_some()).or_else(|| area.widgets.first());
    let title = match front {
        Some(widget) if is_told(widget) => widget.title.as_str(),
        Some(_) => "",
        None => area.about.title.as_str(),
    };
    AreaNoteOwned {
        kind: cut_text(front.map_or("", |widget| widget.kind.as_str())),
        title: cut_text(title),
        source: front.and_then(|widget| widget.source.as_ref()).and_then(source_of),
        context: cut_text(&context(area)),
    }
}

/// `source` as the project keeps it; `None` for one it cannot name, as two tracks of different runs.
fn source_of(source: &WidgetSourceOwned) -> Option<AreaSourceOwned> {
    Some(match source {
        WidgetSourceOwned::Device(source) => AreaSourceOwned::Device {
            role: cut_text(source.role.0.as_str()),
            path: cut_text(source.path.as_str()),
        },
        WidgetSourceOwned::Track(track) => AreaSourceOwned::Track { run: track.run, track: track.track },
        WidgetSourceOwned::Pair(pair) if pair.x.run == pair.y.run => {
            AreaSourceOwned::Pair { run: pair.x.run, x: pair.x.track, y: pair.y.track }
        }
        WidgetSourceOwned::Pair(_) | WidgetSourceOwned::Data(_) | WidgetSourceOwned::Unknown(_) => return None,
    })
}

/// Whether what the widget told may be written. What a later version calls something else counts as a terminal.
fn is_told(widget: &WidgetContextOwned) -> bool {
    match widget.holds {
        Holds::Plain | Holds::Recorded => true,
        Holds::Terminal | Holds::Unknown(_) => false,
    }
}

/// What lay under `area`, a line each, cut to what a note holds.
fn context(area: &AreaOwned) -> String {
    let mut lines = Vec::new();
    for timeline in area.about.timelines.iter() {
        let lanes: Vec<&str> = timeline.tracks.iter().map(|track| track.name.as_str()).collect();
        let more = timeline.tracks_left_out.get();
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        if !lanes.is_empty() {
            lines.push(format!("Lanes: {}{more}", lanes.join(", ")));
        }
    }
    for widget in area.widgets.iter() {
        lines.push(headed(widget));
        if is_told(widget) {
            told(widget, &mut lines);
        }
    }
    let more = area.widgets_left_out.get();
    if more > 0 {
        lines.push(format!("{more} more widgets were not kept"));
    }
    fitted(&lines)
}

/// The widget's kind with its title.
fn headed(widget: &WidgetContextOwned) -> String {
    if widget.title.is_empty() || !is_told(widget) {
        widget.kind.as_str().to_owned()
    } else {
        format!("{}: {}", widget.kind.as_str(), widget.title.as_str())
    }
}

/// Adds to `lines` the widget's line, its fields and the rows of its table, a line each.
fn told(widget: &WidgetContextOwned, lines: &mut Vec<String>) {
    if !widget.line.is_empty() {
        lines.push(widget.line.as_str().to_owned());
    }
    lines.extend(widget.fields.iter().map(|field| format!("{}: {}", field.name.as_str(), field.value.as_str())));
    let Some(cells) = &widget.cells else { return };
    lines.push(cells.columns.iter().map(|name| name.as_str()).collect::<Vec<_>>().join("\t"));
    for row in cells.rows.iter() {
        lines.push(row.cells.iter().map(|cell| cell.as_str()).collect::<Vec<_>>().join("\t"));
    }
    let more = cells.rows_left_out.get();
    if more > 0 {
        lines.push(format!("{more} more rows were not kept"));
    }
}

/// The first of `lines` a note holds, and a line that says how many it does not.
fn fitted(lines: &[String]) -> String {
    let whole = lines.join("\n");
    if whole.len() <= AREA_CONTEXT_MAX {
        return whole;
    }
    let mut taken = 0;
    let fits = |line: &&String| {
        taken += line.len() + 1;
        taken <= AREA_CONTEXT_MAX - LEFT_OUT_BYTES_MAX
    };
    let mut kept: Vec<&str> = lines.iter().take_while(fits).map(String::as_str).collect();
    let left_out = format!("{} more lines did not fit", lines.len() - kept.len());
    kept.push(&left_out);
    kept.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{
        AreaId, AreaTool, ContextFieldOwned, PictureAboutOwned, RunId, SeriesChannel, TileNumber, TrackId, TrackPair, cut_list,
    };
    use ww_si::Count;

    fn widget(kind: &str, holds: Holds) -> WidgetContextOwned {
        WidgetContextOwned {
            tile: Some(TileNumber(4)),
            kind: cut_text(kind),
            title: cut_text("I2C1"),
            source: None,
            holds,
            line: cut_text("3 rows"),
            fields: cut_list([ContextFieldOwned { name: cut_text("address"), value: cut_text("0x48") }]),
            cells: None,
        }
    }

    fn area(widgets: Vec<WidgetContextOwned>) -> AreaOwned {
        AreaOwned {
            id: AreaId(1),
            project: None,
            tool: AreaTool::Rectangle,
            outline: cut_list([]),
            about: PictureAboutOwned {
                title: cut_text("Window"),
                widgets: cut_list([]),
                widgets_left_out: Count::new(0),
                timelines: cut_list([]),
                blanked: cut_list([]),
            },
            widgets: cut_list(widgets),
            widgets_left_out: Count::new(0),
            time: None,
        }
    }

    #[test]
    fn a_table_is_kept_with_what_it_told() {
        let note = of(&area(vec![widget("event table", Holds::Recorded)]));
        assert_eq!((note.kind.as_str(), note.title.as_str()), ("event table", "I2C1"));
        assert_eq!(note.context.as_str(), "event table: I2C1\n3 rows\naddress: 0x48");
    }

    #[test]
    fn a_terminal_is_named_by_its_kind_alone() {
        let note = of(&area(vec![widget("terminal", Holds::Terminal)]));
        assert_eq!((note.kind.as_str(), note.title.as_str()), ("terminal", ""));
        assert_eq!(note.context.as_str(), "terminal");
    }

    #[test]
    fn a_window_without_widgets_is_named_by_its_picture() {
        let note = of(&area(Vec::new()));
        assert_eq!((note.kind.as_str(), note.title.as_str(), note.context.as_str()), ("", "Window", ""));
    }

    #[test]
    fn a_context_too_long_says_how_much_is_missing() {
        let lines = vec!["x".repeat(1023); 20];
        let text = fitted(&lines);
        assert!(text.len() <= AREA_CONTEXT_MAX);
        assert!(text.ends_with("5 more lines did not fit"), "{}", &text[text.len() - 40..]);
    }

    #[test]
    fn two_tracks_of_different_runs_are_no_source_to_open_again() {
        let channel = |run: u8| SeriesChannel {
            run: RunId { record: [run; 16], nonce: 0 },
            track: TrackId(1),
            channel: 0,
        };
        let pair = |x, y| WidgetSourceOwned::Pair(TrackPair { x: channel(x), y: channel(y) });
        assert!(source_of(&pair(1, 1)).is_some());
        assert_eq!(source_of(&pair(1, 2)), None);
    }
}
