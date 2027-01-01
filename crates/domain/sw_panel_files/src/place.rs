//! Other places for the parts of a grid or a free area, written into the text of a panel.
//!
//! Only the words of the places change: comments, order, spaces and every other word stay as the person wrote them. What
//! comes out is read again, and it has to be the same panel with those places and nothing else.

use crate::edit::{Edit, EditError, applied, end_of, name_of, panel_of, part};
use core::ops::Range;
use kdl::{KdlEntry, KdlNode};
use ww_panel::{PanelOwned, Position};
use ww_panel_kdl::{Origin, read};

/// The words of a place, in the order they are written.
const WORDS: [&str; 8] = ["column", "row", "column-span", "row-span", "x", "y", "width", "height"];

/// The text of the panel `text` with each part named in `places` at its new place.
///
/// ```
/// use sw_panel_files::place::with_places;
/// use sw_panel_files::{Count, Index, Position};
///
/// let text = "panel p title=\"P\" words=1 {\n    grid g columns=4 {\n        text t says=\"Hi\" column=1 row=1 // the first\n    }\n}\n";
/// let to = Position::Cell {
///     column: Index::new(2),
///     row: Index::new(0),
///     columns: Count::new(2),
///     rows: Count::new(1),
/// };
/// let moved = with_places(text, &[("t".to_owned(), to)])?;
/// assert!(moved.contains("column=3 row=1 column-span=2 // the first"));
/// # Ok::<(), sw_panel_files::edit::EditError>(())
/// ```
///
/// # Errors
///
/// [EditError] when the text is no panel, has no such part, or would be no panel or another one with these places.
pub fn with_places(text: &str, places: &[(String, Position)]) -> Result<String, EditError> {
    let (mut wanted, document) = panel_of(text)?;
    let mut edits = Vec::new();
    for (id, place) in places {
        let no_part = || EditError::NoPart(id.clone());
        put(&mut wanted, id, *place).ok_or_else(no_part)?;
        let node = part(&document, id).ok_or_else(no_part)?;
        edits.extend(edits_of(node, *place, text).ok_or(EditError::Form)?);
    }
    let written = applied(text, edits);
    let is_wanted = read(&written, Origin::Program).map_err(EditError::Panel)? == wanted;
    is_wanted.then_some(written).ok_or(EditError::Form)
}

/// Gives the part `id` of `panel` its place; `None` where there is none.
pub(crate) fn put(panel: &mut PanelOwned, id: &str, place: Position) -> Option<()> {
    let node = panel.nodes.iter_mut().find(|node| node.id == id)?;
    node.position = Some(place);
    Some(())
}

/// What changes in `node` for `place`; `None` for a place without words, and where its bytes in `text` are not found.
fn edits_of(node: &KdlNode, place: Position, text: &str) -> Option<Vec<Edit>> {
    let mut edits = Vec::new();
    let mut added = String::new();
    for (word, number) in words_of(place)? {
        match node.entries().iter().find(|entry| name_of(entry) == Some(word)) {
            Some(entry) if entry.value().as_integer() == Some(i128::from(number)) => {}
            Some(entry) => edits.push(Edit { at: value_at(entry, text)?, text: number.to_string() }),
            // a part of one cell needs no word for it
            None if word.ends_with("-span") && number == 1 => {}
            None => added.push_str(&format!(" {word}={number}")),
        }
    }
    if !added.is_empty() {
        let entries = node.entries();
        let of_place = entries.iter().rfind(|entry| name_of(entry).is_some_and(|name| WORDS.contains(&name)));
        let end = end_of(of_place.or(entries.last())?);
        edits.push(Edit { at: end..end, text: added });
    }
    Some(edits)
}

/// The words of `place` with their numbers as the text counts them: columns and rows from 1. `None` for a place of a
/// newer version.
pub(crate) fn words_of(place: Position) -> Option<[(&'static str, u32); 4]> {
    Some(match place {
        Position::Cell { column, row, columns, rows } => [
            ("column", u32::from(column.get()).saturating_add(1)),
            ("row", u32::from(row.get()).saturating_add(1)),
            ("column-span", u32::from(columns.get())),
            ("row-span", u32::from(rows.get())),
        ],
        Position::Points { x, y, width, height } => [
            ("x", u32::from(x.get())),
            ("y", u32::from(y.get())),
            ("width", u32::from(width.get())),
            ("height", u32::from(height.get())),
        ],
        Position::Unknown(_) => return None,
    })
}

/// Where the value of the property `entry` stands in `text`.
fn value_at(entry: &KdlEntry, text: &str) -> Option<Range<usize>> {
    let written = entry.format()?.value_repr.as_str();
    let end = end_of(entry);
    let at = end.checked_sub(written.len())?..end;
    (text.get(at.clone())? == written).then_some(at)
}

#[cfg(test)]
mod tests {
    use super::with_places;
    use crate::edit::EditError;
    use ww_panel::{Count, Index, Position};

    const GRID: &str = r#"// the bench of room 3
panel supply title="Bench" words=1 {
    uses {
        setting v help="has the id of a part below"
    }
    /* two columns
       are enough */
    grid g columns=12 {
        text t says="column=1 row=1"   column=1 row=1 column-span=6 // kept: column=9
        /- text old says="Gone" column=1 row=9
        text v row=2 says="Below" \
            column = 3 label="Words after the place"
        text w says="Alone" column=12 row=12;
    }
}
"#;

    const FREE: &str = "panel p title=\"P\" words=1 {\n  free f area-width=400 area-height=300 {\n    text t says=\"Hi\" x=10 y=20 width=100 height=40 // here\n  }\n}\n";

    fn cell(column: u8, row: u16, columns: u8, rows: u16) -> Position {
        Position::Cell {
            column: Index::new(column),
            row: Index::new(row),
            columns: Count::new(columns),
            rows: Count::new(rows),
        }
    }

    #[test]
    fn a_move_changes_the_words_of_the_place_alone() {
        let places = [("t".to_owned(), cell(6, 0, 6, 1)), ("v".to_owned(), cell(0, 4, 3, 2))];
        let moved = with_places(GRID, &places).expect("both places are free");
        let expected = GRID
            .replace("column=1 row=1 column-span=6 // kept", "column=7 row=1 column-span=6 // kept")
            .replace("text v row=2", "text v row=5")
            .replace("column = 3 label", "column = 1 column-span=3 row-span=2 label");
        assert_eq!(moved, expected);
    }

    #[test]
    fn a_part_of_one_cell_gets_no_word_for_it() {
        let moved = with_places(GRID, &[("w".to_owned(), cell(0, 11, 1, 1))]).expect("the place is free");
        assert_eq!(moved, GRID.replace("column=12 row=12;", "column=1 row=12;"));
        let back = with_places(&moved, &[("w".to_owned(), cell(11, 11, 1, 1))]).expect("the place is free");
        assert_eq!(back, GRID);
    }

    #[test]
    fn a_place_in_points_is_written_as_points() {
        let to = Position::Points {
            x: Count::new(0),
            y: Count::new(20),
            width: Count::new(120),
            height: Count::new(64),
        };
        let moved = with_places(FREE, &[("t".to_owned(), to)]).expect("it is inside the area");
        assert_eq!(moved, FREE.replace("x=10 y=20 width=100 height=40", "x=0 y=20 width=120 height=64"));
    }

    #[test]
    fn no_places_leave_the_text_as_it_is() {
        assert_eq!(with_places(GRID, &[]).expect("a good panel"), GRID);
        let same = [("t".to_owned(), cell(0, 0, 6, 1))];
        assert_eq!(with_places(GRID, &same).expect("where it is"), GRID);
    }

    #[test]
    fn a_place_the_panel_may_not_have_is_refused() {
        let over = with_places(GRID, &[("w".to_owned(), cell(0, 0, 1, 1))]);
        assert!(matches!(over, Err(EditError::Panel(_))), "t stands there: {over:?}");
        let outside = with_places(GRID, &[("w".to_owned(), cell(11, 0, 2, 1))]);
        assert!(matches!(outside, Err(EditError::Panel(_))), "past the last column: {outside:?}");
        let nobody = with_places(GRID, &[("old".to_owned(), cell(0, 20, 1, 1))]);
        assert!(matches!(nobody, Err(EditError::NoPart(_))), "it is commented out: {nobody:?}");
        let broken = with_places("panel p {", &[]);
        assert!(matches!(broken, Err(EditError::Panel(_))), "{broken:?}");
    }
}
