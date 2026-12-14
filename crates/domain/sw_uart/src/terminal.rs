//! The terminal: received bytes through alacritty's escape-code parser onto its grid, with scrollback, and the answers
//! the device's queries ask for (a cursor position report).

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line as Row};
use alacritty_terminal::term::{Config, Term};
use alacritty_terminal::vte::ansi::Processor;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use ww_si::Count;
use ww_si::units::{Char, Line};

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
pub struct Answers {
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

    /// The terminal, for drawing its grid.
    #[must_use]
    pub fn term(&self) -> &Term<Answers> {
        &self.term
    }

    /// The next answer to a query of the device, to be sent to it, if any.
    #[must_use]
    pub fn next_answer(&self) -> Option<String> {
        self.answers.try_recv().ok()
    }

    /// The text of every row, scrollback first, trailing blanks cut.
    #[must_use]
    pub fn rows(&self) -> Vec<String> {
        let grid = self.term.grid();
        let top = grid.topmost_line().0;
        let bottom = grid.bottommost_line().0;
        (top..=bottom)
            .map(|row| {
                let line = &grid[Row(row)];
                let text: String = (0..grid.columns()).map(|column| line[Column(column)].c).collect();
                text.trim_end().to_owned()
            })
            .collect()
    }

    /// Empties the screen and the scrollback.
    pub fn clear(&mut self) {
        *self = Self::new(self.size);
    }
}

#[cfg(test)]
mod tests {
    use super::{Size, Terminal};
    use alacritty_terminal::index::{Column, Line as Row, Point};
    use alacritty_terminal::vte::ansi::{Color, NamedColor};
    use ww_si::Count;

    fn small() -> Size {
        Size { columns: Count::new(10), rows: Count::new(3) }
    }

    #[test]
    fn bytes_onto_the_grid() {
        let mut terminal = Terminal::new(small());
        terminal.feed(b"boot\r\n\x1b[31mERR\x1b[0m ok\r\n10%\r50%");
        assert_eq!(terminal.rows(), ["boot", "ERR ok", "50%"]);
        let red = &terminal.term().grid()[Point::new(Row(1), Column(0))];
        assert_eq!((red.c, red.fg), ('E', Color::Named(NamedColor::Red)));
    }

    #[test]
    fn scrollback_and_clear() {
        let mut terminal = Terminal::new(small());
        terminal.feed(b"a\r\nb\r\nc\r\nd\r\ne");
        assert_eq!(terminal.rows(), ["a", "b", "c", "d", "e"]);
        terminal.clear();
        assert_eq!(terminal.rows(), ["", "", ""]);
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
