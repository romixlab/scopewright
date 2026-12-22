//! The Portwright board (B153 rev B) as the Pins panel draws it, in millimetres: `assets/board.json`, from the board's
//! KiCad file. The part names are the board's: `J501` the plug, `J401` the receptacle to the computer, `J701` the header.

use serde::Deserialize;
use std::sync::LazyLock;
use ve_device::{Board, BoardPart, PathError};

/// The header's name, its first pin, the distance between two and how many it has.
const HEADER: (&str, [f32; 2], f32, u8) = ("J701", [24.34, 1.8], 2.54, 12);

/// The drawing as its file holds it.
#[derive(Deserialize)]
struct Drawing {
    outline: String,
    /// Each hole's middle and its diameter.
    holes: Vec<[f32; 3]>,
    /// The places of the small parts: left, top, width, height.
    small: Vec<[f32; 4]>,
    parts: Vec<Part>,
}

/// A part that is told from the others.
#[derive(Deserialize)]
struct Part {
    name: String,
    plug: bool,
    body: [f32; 4],
    lines: String,
    /// The contacts by the names of their pins.
    contacts: Vec<(String, [f32; 4])>,
}

impl Part {
    fn drawn(self) -> Result<BoardPart, PathError> {
        let part = match (self.name == HEADER.0, self.plug) {
            (true, _) => return Ok(BoardPart::header(HEADER.0, HEADER.1, HEADER.2, HEADER.3)),
            (false, true) => BoardPart::plug(&self.name, self.body),
            (false, false) => BoardPart::chip(&self.name, self.body),
        };
        let part = part.lines(&self.lines)?;
        Ok(self.contacts.iter().fold(part, |part, (name, place)| part.contact(name, *place)))
    }
}

/// The board, or why its drawing cannot be read.
pub static BOARD: LazyLock<Result<Board, String>> = LazyLock::new(|| {
    let drawing = serde_json::from_str(include_str!("../assets/board.json")).map_err(|why| why.to_string())?;
    drawn(drawing).map_err(|why| why.to_string())
});

fn drawn(drawing: Drawing) -> Result<Board, PathError> {
    let mut board = Board::new(&drawing.outline)?.small_parts(drawing.small);
    for [x, y, diameter] in drawing.holes {
        board = board.hole([x, y], diameter);
    }
    for part in drawing.parts {
        board = board.part(part.drawn()?);
    }
    Ok(board)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drawing_is_read() {
        assert_eq!(BOARD.as_ref().err(), None);
    }
}
