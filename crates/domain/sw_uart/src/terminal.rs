//! The terminal: received bytes through alacritty's escape-code parser onto its grid, with scrollback, and the answers
//! the device's queries ask for (a cursor position report).

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line as Row};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use ww_si::units::{Char, Line};
use ww_si::{Count, Index};

/// Most lines kept above the screen.
pub const SCROLLBACK_MAX: Count<Line, u32> = Count::new(10_000);

/// Most answers to the device's queries waiting to be sent; later ones are dropped, as a device that floods queries
/// gets no answer to each.
pub const ANSWERS_MAX: usize = 64;

/// The size of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// Characters per row.
    pub columns: Count<Char, u16>,
    /// Rows on the screen.
    pub rows: Count<Line, u16>,
}

impl Size {
    /// The size of a classic console: 80 columns by 24 rows.
    pub const CONSOLE: Self = Self { columns: Count::new(80), rows: Count::new(24) };

    /// This size, at least one column by one row.
    fn at_least_one(self) -> Self {
        Self {
            columns: Count::new(self.columns.get().max(1)),
            rows: Count::new(self.rows.get().max(1)),
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        usize::from(self.rows.get())
    }

    fn columns(&self) -> usize {
        usize::from(self.columns.get())
    }
}

/// Collects what the terminal must send back to the device.
#[derive(Debug)]
struct Answers {
    sender: SyncSender<String>,
}

impl EventListener for Answers {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(text) = event {
            // A full queue drops the answer; a dropped terminal needs none.
            match self.sender.try_send(text) {
                Ok(()) | Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {}
            }
        }
    }
}

/// The colour of a run of text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    /// The view's own text colour.
    Default,
    /// One of the 16 ANSI colours: 0 black to 7 white, 8 to 15 their bright forms.
    Ansi(u8),
    /// A colour the device gave exactly.
    Rgb([u8; 3]),
}

/// Text of one row in one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    /// The text.
    pub text: String,
    /// Its colour.
    pub ink: Ink,
    /// Whether it is bold.
    pub bold: bool,
}

/// The ink of a cell's foreground colour.
fn ink(color: Color) -> Ink {
    match color {
        Color::Named(named) => named_ink(named),
        Color::Spec(rgb) => Ink::Rgb([rgb.r, rgb.g, rgb.b]),
        Color::Indexed(index) => indexed_ink(index),
    }
}

fn named_ink(named: NamedColor) -> Ink {
    let index = named as usize;
    // Black to BrightWhite come first, 0 to 15; the dim forms come after Cursor, in the same order as 0 to 7.
    let dim = NamedColor::DimBlack as usize;
    match index {
        0..=15 => Ink::Ansi(u8::try_from(index).expect("below 16")),
        _ if (dim..dim + 8).contains(&index) => Ink::Ansi(u8::try_from(index - dim).expect("below 8")),
        _ => Ink::Default,
    }
}

/// The xterm colour numbered `color`: the 16 ANSI colours, a 6 by 6 by 6 cube, then 24 greys.
fn indexed_ink(color: u8) -> Ink {
    const CUBE: u8 = 16;
    const GREYS: u8 = 232;
    let level = |step: u8| if step == 0 { 0 } else { 55 + step * 40 };
    match color {
        0..CUBE => Ink::Ansi(color),
        CUBE..GREYS => {
            let at = color - CUBE;
            Ink::Rgb([level(at / 36), level(at / 6 % 6), level(at % 6)])
        }
        GREYS.. => {
            let grey = 8 + (color - GREYS) * 10;
            Ink::Rgb([grey; 3])
        }
    }
}

/// The runs of `cells`, trailing blanks cut.
fn runs<'a>(cells: impl Iterator<Item = &'a Cell>) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for cell in cells {
        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let (ink, bold) = (ink(cell.fg), cell.flags.contains(Flags::BOLD));
        match runs.last_mut() {
            Some(run) if run.ink == ink && run.bold == bold => run.text.push(cell.c),
            _ => runs.push(Run { text: cell.c.to_string(), ink, bold }),
        }
    }
    while let Some(run) = runs.last_mut() {
        let kept = run.text.trim_end().len();
        run.text.truncate(kept);
        if !run.text.is_empty() {
            break;
        }
        runs.pop();
    }
    runs
}

/// A terminal fed with the bytes a port received.
pub struct Terminal {
    term: Term<Answers>,
    parser: Processor,
    answers: Receiver<String>,
    size: Size,
}

impl core::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Terminal").field("size", &self.size).finish_non_exhaustive()
    }
}

impl Default for Terminal {
    fn default() -> Self {
        Self::new(Size::CONSOLE)
    }
}

impl Terminal {
    /// An empty terminal of `size`.
    #[must_use]
    pub fn new(size: Size) -> Self {
        let size = size.at_least_one();
        let (sender, answers) = sync_channel(ANSWERS_MAX);
        let history = usize::try_from(SCROLLBACK_MAX.get()).expect("the scrollback limit fits usize");
        let config = Config { scrolling_history: history, ..Config::default() };
        Self {
            term: Term::new(config, &size, Answers { sender }),
            parser: Processor::new(),
            answers,
            size,
        }
    }

    /// Takes received bytes.
    pub fn feed(&mut self, bytes: &[u8]) {
        self.parser.advance(&mut self.term, bytes);
    }

    /// Changes the size of the screen; the text reflows as a terminal's does.
    pub fn resize(&mut self, size: Size) {
        let size = size.at_least_one();
        if size != self.size {
            self.size = size;
            self.term.resize(size);
        }
    }

    /// The size of the screen.
    #[must_use]
    pub fn size(&self) -> Size {
        self.size
    }

    /// The next answer to a query of the device, to be sent to it, if any.
    #[must_use]
    pub fn next_answer(&self) -> Option<String> {
        self.answers.try_recv().ok()
    }

    /// How many rows it shows: the scrollback, then the screen down to the cursor or its last text, whichever is
    /// lower; the blank rows under them are left out.
    #[must_use]
    pub fn row_count(&self) -> Count<Line, u32> {
        let grid = self.term.grid();
        let history = u32::try_from(grid.history_size()).expect("the scrollback is bounded by SCROLLBACK_MAX");
        let cursor = u32::try_from(grid.cursor.point.line.0).expect("the cursor is on the screen");
        let screen = u32::try_from(grid.screen_lines()).expect("the screen is bounded by its size");
        let text = (0..screen).rev().find(|row| !self.runs(Index::new(history + row)).is_empty());
        Count::new(history + cursor.max(text.unwrap_or(0)) + 1)
    }

    /// The runs of the row `at`, counted from the oldest row of the scrollback; empty past the last row.
    #[must_use]
    pub fn runs(&self, at: Index<Line, u32>) -> Vec<Run> {
        let grid = self.term.grid();
        let top = grid.topmost_line().0;
        let row = i32::try_from(at.get()).ok().and_then(|at| top.checked_add(at));
        match row {
            Some(row) if row <= grid.bottommost_line().0 => {
                let line = &grid[Row(row)];
                runs((0..grid.columns()).map(|column| &line[Column(column)]))
            }
            _ => Vec::new(),
        }
    }

    /// The text of every row, scrollback first, trailing blanks cut.
    #[must_use]
    pub fn rows(&self) -> Vec<String> {
        (0..self.row_count().get())
            .map(|at| self.runs(Index::new(at)).into_iter().map(|run| run.text).collect())
            .collect()
    }

    /// Empties the screen and the scrollback.
    pub fn clear(&mut self) {
        *self = Self::new(self.size);
    }
}

#[cfg(test)]
mod tests {
    use super::{Ink, Run, Size, Terminal};
    use ww_si::{Count, Index};

    fn small() -> Size {
        Size { columns: Count::new(10), rows: Count::new(3) }
    }

    #[test]
    fn bytes_onto_the_grid() {
        let mut terminal = Terminal::new(small());
        terminal.feed(b"boot\r\n\x1b[31mERR\x1b[0m ok\r\n10%\r50%");
        assert_eq!(terminal.rows(), ["boot", "ERR ok", "50%"]);
        let run = |text: &str, ink| Run { text: text.to_owned(), ink, bold: false };
        assert_eq!(terminal.runs(Index::new(1)), [run("ERR", Ink::Ansi(1)), run(" ok", Ink::Default)]);
        assert_eq!(terminal.runs(Index::new(3)), [], "past the last row");
    }

    #[test]
    fn colours_by_index_and_bold() {
        let mut terminal = Terminal::new(small());
        terminal.feed(b"\x1b[1;92ma\x1b[0;38;5;196mb\x1b[38;5;244mc\x1b[38;2;1;2;3md");
        let inks: Vec<(Ink, bool)> = terminal.runs(Index::new(0)).iter().map(|run| (run.ink, run.bold)).collect();
        let expected = [
            (Ink::Ansi(10), true),
            (Ink::Rgb([255, 0, 0]), false),
            (Ink::Rgb([128; 3]), false),
            (Ink::Rgb([1, 2, 3]), false),
        ];
        assert_eq!(inks, expected);
    }

    #[test]
    fn scrollback_and_clear() {
        let mut terminal = Terminal::new(small());
        terminal.feed(b"a\r\nb\r\nc\r\nd\r\ne");
        assert_eq!(terminal.rows(), ["a", "b", "c", "d", "e"]);
        terminal.clear();
        assert_eq!(terminal.rows(), [""], "only the cursor's row");
    }

    #[test]
    fn cut_bytes_and_utf8() {
        let mut terminal = Terminal::new(small());
        for byte in "µs \x1b[1mx".as_bytes() {
            terminal.feed(&[*byte]);
        }
        assert_eq!(terminal.rows().first().map(String::as_str), Some("µs x"));
    }

    #[test]
    fn answers_a_cursor_query() {
        let mut terminal = Terminal::new(small());
        terminal.feed(b"ab\x1b[6n");
        assert_eq!(terminal.next_answer().as_deref(), Some("\x1b[1;3R"));
        assert_eq!(terminal.next_answer(), None);
    }

    #[test]
    fn resize_keeps_text() {
        let mut terminal = Terminal::new(small());
        terminal.feed(b"hello");
        terminal.resize(Size { columns: Count::new(0), rows: Count::new(5) });
        assert_eq!(terminal.size(), Size { columns: Count::new(1), rows: Count::new(5) });
        terminal.resize(small());
        assert!(terminal.rows().concat().contains("hello"), "{:?}", terminal.rows());
    }
}
