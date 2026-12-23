//! The last line of a dongle's console.

use ww_si::Bytes;

/// The longest line kept; the rest of a longer one is left out.
pub const LINE_MAX: Bytes<u32> = Bytes::new(256);

/// Where a terminal's escape sequence is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Escape {
    /// Outside of one.
    #[default]
    None,
    /// After the escape byte.
    Begun,
    /// Inside a control sequence, which a letter ends: `[32m`.
    Control,
}

/// The console as a tile shows it: its last line that says something.
#[derive(Debug, Clone, Default)]
pub struct Console {
    /// The bytes of the line that is still being written.
    open: Vec<u8>,
    /// The last whole line.
    whole: Option<String>,
    escape: Escape,
}

impl Console {
    /// Takes `bytes` as the plug's UART received them.
    pub fn take(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.byte(byte);
        }
    }

    /// The last line that says something, also one without its end yet, as a prompt is; `None` before the first.
    pub fn line(&self) -> Option<String> {
        text(&self.open).or_else(|| self.whole.clone())
    }

    fn byte(&mut self, byte: u8) {
        self.escape = match (self.escape, byte) {
            (_, 0x1B) => Escape::Begun,
            (Escape::Begun, b'[') => Escape::Control,
            (Escape::Control, 0x40..=0x7E) | (Escape::Begun, _) => Escape::None,
            (Escape::Control, _) => Escape::Control,
            (Escape::None, b'\n' | b'\r') => {
                self.whole = text(&self.open).or_else(|| self.whole.take());
                self.open.clear();
                Escape::None
            }
            (Escape::None, _) => {
                if self.open.len() < usize::try_from(LINE_MAX.get()).unwrap_or(usize::MAX) {
                    self.open.push(byte);
                }
                Escape::None
            }
        };
    }
}

/// `line` as text without control characters; `None` for one that says nothing.
fn text(line: &[u8]) -> Option<String> {
    let text: String = String::from_utf8_lossy(line).chars().filter(|c| !c.is_control()).collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_line_that_says_something_stays() {
        let mut console = Console::default();
        assert_eq!(console.line(), None);
        console.take(b"boot 1/3\r\nboot 2/3 pas");
        assert_eq!(console.line().as_deref(), Some("boot 2/3 pas"));
        console.take(b"sed\r\n\r\n   \r\n");
        assert_eq!(console.line().as_deref(), Some("boot 2/3 passed"));
        console.take(b"login: ");
        assert_eq!(console.line().as_deref(), Some("login:"));
    }

    #[test]
    fn colours_and_broken_bytes_do_not_reach_the_line() {
        let mut console = Console::default();
        console.take(b"\x1b[1;3");
        console.take(b"2mI (4182) wifi\x1b[0m: \x07up\n");
        assert_eq!(console.line().as_deref(), Some("I (4182) wifi: up"));
        console.take(b"\xff\xfeok");
        assert_eq!(console.line().as_deref(), Some("\u{FFFD}\u{FFFD}ok"));
    }

    #[test]
    fn a_line_without_an_end_is_cut() {
        let mut console = Console::default();
        console.take(&[b'a'; 10_000]);
        assert_eq!(console.line().map(|line| line.len()), Some(256));
    }
}
