//! The word in a pixel font 8 rows high, one row per bit lane: each glyph 6 columns wide, 1 column between glyphs.

/// The word the loop draws.
pub const WORD: &str = "SCOPEWRIGHT";

/// Rows a glyph stands on, top to bottom: one bit lane each.
pub const ROWS: u8 = 8;

/// Columns of one glyph.
const GLYPH_COLUMNS: usize = 6;

/// Columns of the whole word: 11 glyphs and the 10 gaps between them.
pub const WORD_COLUMNS: usize = WORD.len() * (GLYPH_COLUMNS + 1) - 1;

/// A glyph as rows of `#` (lit) and `.` (dark), the top row first.
type Glyph = [&'static [u8; GLYPH_COLUMNS]; ROWS as usize];

const S: Glyph = [
    b"######", b"##....", b"##....", b"######", b"....##", b"....##", b"....##", b"######",
];
const C: Glyph = [
    b"######", b"##....", b"##....", b"##....", b"##....", b"##....", b"##....", b"######",
];
const O: Glyph = [
    b"######", b"##..##", b"##..##", b"##..##", b"##..##", b"##..##", b"##..##", b"######",
];
const P: Glyph = [
    b"######", b"##..##", b"##..##", b"######", b"##....", b"##....", b"##....", b"##....",
];
const E: Glyph = [
    b"######", b"##....", b"##....", b"#####.", b"##....", b"##....", b"##....", b"######",
];
const W: Glyph = [
    b"#....#", b"#....#", b"#....#", b"#.##.#", b"#.##.#", b"#.##.#", b"#.##.#", b"######",
];
const R: Glyph = [
    b"######", b"##..##", b"##..##", b"######", b"##.##.", b"##..##", b"##..##", b"##..##",
];
const I: Glyph = [
    b"######", b"..##..", b"..##..", b"..##..", b"..##..", b"..##..", b"..##..", b"######",
];
const G: Glyph = [
    b"######", b"##....", b"##....", b"##....", b"##.###", b"##..##", b"##..##", b"######",
];
const H: Glyph = [
    b"##..##", b"##..##", b"##..##", b"######", b"##..##", b"##..##", b"##..##", b"##..##",
];
const T: Glyph = [
    b"######", b"..##..", b"..##..", b"..##..", b"..##..", b"..##..", b"..##..", b"..##..",
];

/// The glyphs of [WORD], in order.
const GLYPHS: [Glyph; WORD.len()] = [S, C, O, P, E, W, R, I, G, H, T];

/// Which rows of each column of the word are lit: bit `r` for row `r`, row 0 the top.
pub const COLUMNS: [u8; WORD_COLUMNS] = columns();

/// The column of the word that holds the word again, smaller, for the deep zoom: the O's left stroke, lit on every
/// row, so the smaller word shows whole on all 8 lanes.
pub const ZOOM_COLUMN: usize = 2 * (GLYPH_COLUMNS + 1);

const fn columns() -> [u8; WORD_COLUMNS] {
    let mut out = [0; WORD_COLUMNS];
    let mut glyph = 0;
    while glyph < GLYPHS.len() {
        let mut column = 0;
        while column < GLYPH_COLUMNS {
            let mut rows = 0u8;
            let mut row = 0;
            while row < ROWS as usize {
                if GLYPHS[glyph][row][column] == b'#' {
                    rows |= 1 << row;
                }
                row += 1;
            }
            out[glyph * (GLYPH_COLUMNS + 1) + column] = rows;
            column += 1;
        }
        glyph += 1;
    }
    out
}

const _: () = assert!(WORD_COLUMNS == 76, "the word is 76 columns wide, as the loop's design times it");
const _: () = assert!(COLUMNS[ZOOM_COLUMN] == u8::MAX, "the zoom column is lit on every row");

#[cfg(test)]
mod tests {
    use super::{COLUMNS, ROWS, WORD_COLUMNS};

    /// The word as text, one line per row, for a reader to see.
    fn drawn() -> Vec<String> {
        (0..ROWS)
            .map(|row| COLUMNS.iter().map(|c| if c & (1 << row) != 0 { '#' } else { '.' }).collect())
            .collect()
    }

    #[test]
    fn the_word_reads_as_drawn_with_a_dark_column_between_glyphs() {
        let rows = drawn();
        assert_eq!(rows[0], "######.######.######.######.######.#....#.######.######.######.##..##.######");
        assert_eq!(rows[7], "######.######.######.##.....######.######.##..##.######.######.##..##...##..");
        for gap in (6..WORD_COLUMNS).step_by(7) {
            assert_eq!(COLUMNS[gap], 0, "column {gap} is the gap after a glyph");
        }
    }
}
