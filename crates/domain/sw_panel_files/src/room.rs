//! Where a new part goes in its container: the first free place, or the free one next to where it was dropped.

use crate::edit::EditError;
use crate::word::Word;
use core::ops::Range;
use ww_panel::limits::GRID_ROWS_MAX;
use ww_panel::{Count, Index, KindOwned, NodeIndex, PanelOwned, Position};

/// How far apart the places are that are tried in a free area, in points.
const STEP: usize = 16;

/// Columns and rows, or points: from the left and from the top.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Block {
    across: Range<u16>,
    down: Range<u16>,
}

impl Block {
    fn at((across, down): (u16, u16), (width, height): (u16, u16)) -> Self {
        Self {
            across: across..across.saturating_add(width),
            down: down..down.saturating_add(height),
        }
    }

    fn of(place: Position) -> Option<Self> {
        Some(match place {
            Position::Cell { column, row, columns, rows } => Self::at((column.get().into(), row.get()), (columns.get().into(), rows.get())),
            Position::Points { x, y, width, height } => Self::at((x.get(), y.get()), (width.get(), height.get())),
            Position::Unknown(_) => return None,
        })
    }

    fn is_over(&self, other: &Self) -> bool {
        let over = |a: &Range<u16>, b: &Range<u16>| a.start < b.end && b.start < a.end;
        over(&self.across, &other.across) && over(&self.down, &other.down)
    }
}

/// The place of a new part `word` in the container `into` of `panel`, next to `near` where that is given. `None` in a container
/// whose parts stand in order.
///
/// # Errors
///
/// [EditError::NoRoom] when the container is full.
pub(crate) fn room(panel: &PanelOwned, into: Option<NodeIndex>, word: Word, near: Option<Position>) -> Result<Option<Position>, EditError> {
    let Some(node) = into.and_then(|at| panel.nodes.get(usize::from(at.get()))) else {
        return Ok(None);
    };
    let taken = panel.nodes.iter().filter(|part| part.parent == into);
    let taken: Vec<Block> = taken.filter_map(|part| Block::of(part.position?)).collect();
    let near = near.and_then(Block::of).map(|block| (block.across.start, block.down.start));
    let place = match &node.kind {
        KindOwned::Grid { columns } => in_grid(columns.get(), &taken, cells(word, columns.get()), near),
        KindOwned::Free { width, height } => {
            let side = (width.get(), height.get());
            let (wide, high) = points(word);
            in_area(side, &taken, (wide.min(side.0), high.min(side.1)), near)
        }
        _ => return Ok(None),
    };
    place.map(Some).ok_or_else(|| EditError::NoRoom(node.id.clone()))
}

/// How many columns and rows a new part gets in a grid of `columns`.
fn cells(word: Word, columns: u8) -> (u16, u16) {
    let (share, rows) = match word {
        Word::Section | Word::Tabs | Word::Grid | Word::Free => (1, 6),
        Word::Row => (1, 1),
        Word::Chart | Word::Table => (2, 3),
        _ => (3, 1),
    };
    (u16::from(columns.div_ceil(share).max(1)), rows)
}

/// How wide and how high a new part is in a free area, in points.
fn points(word: Word) -> (u16, u16) {
    match word {
        Word::Section | Word::Tabs | Word::Grid | Word::Free => (320, 200),
        Word::Row => (320, 48),
        Word::Chart | Word::Table => (320, 120),
        _ => (200, 48),
    }
}

fn in_grid(columns: u8, taken: &[Block], block: (u16, u16), near: Option<(u16, u16)>) -> Option<Position> {
    let last = (u16::from(columns).checked_sub(block.0)?, GRID_ROWS_MAX.get().checked_sub(block.1)?);
    let is_free = |at: (u16, u16)| !taken.iter().any(|there| there.is_over(&Block::at(at, block)));
    let (column, row) = match near {
        Some((column, row)) => {
            let column = column.min(last.0);
            let mut row = (row.min(last.1)..=last.1).find(|row| is_free((column, *row)))?;
            // as the board has it: no gap over a part that was dropped
            while row > 0 && is_free((column, row - 1)) {
                row -= 1;
            }
            (column, row)
        }
        None => (0..=last.1).flat_map(|row| (0..=last.0).map(move |column| (column, row))).find(|at| is_free(*at))?,
    };
    Some(Position::Cell {
        column: Index::new(u8::try_from(column).ok()?),
        row: Index::new(row),
        columns: Count::new(u8::try_from(block.0).ok()?),
        rows: Count::new(block.1),
    })
}

/// In a free area a part may lie over another one: so it stands where it was dropped.
fn in_area(side: (u16, u16), taken: &[Block], block: (u16, u16), near: Option<(u16, u16)>) -> Option<Position> {
    let last = (side.0.checked_sub(block.0)?, side.1.checked_sub(block.1)?);
    let is_free = |at: (u16, u16)| !taken.iter().any(|there| there.is_over(&Block::at(at, block)));
    let (x, y) = match near {
        Some((x, y)) => (x.min(last.0), y.min(last.1)),
        None => {
            let rows = (0..=last.1).step_by(STEP);
            rows.flat_map(|y| (0..=last.0).step_by(STEP).map(move |x| (x, y))).find(|at| is_free(*at))?
        }
    };
    Some(Position::Points {
        x: Count::new(x),
        y: Count::new(y),
        width: Count::new(block.0),
        height: Count::new(block.1),
    })
}
