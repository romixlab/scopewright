//! What a terminal feeds its screen: the bytes as they came, or with the time before each line, or as hex; and what
//! is typed, for a device that does not send it back (UART-6).

use crate::send::LineEnding;
use std::borrow::Cow;

/// The bytes of one row of hex.
// spirit-level: allow(exact-units-plain-number) a bound on the turns of a loop
const ROW: u8 = 16;

/// Dim, and back to the weight before it: the colour the device set stays.
const DIM: &str = "\x1b[2m";
const PLAIN: &str = "\x1b[22m";

/// How what comes is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    /// The time stands before each line.
    pub stamps: bool,
    /// As hex bytes.
    pub hex: bool,
}

/// The state of the screen's last line, between two chunks.
#[derive(Debug, Clone, Default)]
pub struct Screen {
    look: Look,
    /// Something stands on the last line.
    is_in_line: bool,
    /// The hex bytes on the last row.
    // spirit-level: allow(exact-units-plain-number) a place in a row
    column: u8,
}

impl Screen {
    /// Shows what comes from now on as `look` says; what the screen has stays. Gives what ends the line of the old look.
    pub fn set(&mut self, look: Look) -> Vec<u8> {
        if look == self.look {
            return Vec::new();
        }
        let is_same_kind = look.hex == self.look.hex;
        self.look = look;
        if is_same_kind {
            return Vec::new();
        }
        self.column = 0;
        if std::mem::take(&mut self.is_in_line) {
            b"\r\n".to_vec()
        } else {
            Vec::new()
        }
    }

    /// What the screen is fed for `bytes`, which came at `now`, as the time is written.
    #[must_use]
    pub fn text<'b>(&mut self, bytes: &'b [u8], now: &str) -> Cow<'b, [u8]> {
        if self.look.hex {
            return self.hex(bytes, now).into();
        }
        if !self.look.stamps {
            if let Some(last) = bytes.last() {
                self.is_in_line = *last != b'\n';
            }
            return bytes.into();
        }
        let mut out = Vec::with_capacity(bytes.len());
        for &byte in bytes {
            // an empty line gets its time too, but a CR that comes before the LF is no text of it
            if !self.is_in_line && byte != b'\r' {
                stamp(&mut out, now);
                self.is_in_line = true;
            }
            out.push(byte);
            if byte == b'\n' {
                self.is_in_line = false;
            }
        }
        out.into()
    }

    fn hex(&mut self, bytes: &[u8], now: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity(bytes.len().saturating_mul(3));
        for byte in bytes {
            if self.column == ROW {
                out.extend_from_slice(b"\r\n");
                self.column = 0;
            }
            if self.column == 0 && self.look.stamps {
                stamp(&mut out, now);
            }
            out.extend_from_slice(format!("{byte:02x} ").as_bytes());
            self.column = self.column.saturating_add(1);
            self.is_in_line = true;
        }
        out
    }
}

/// Adds the time `now` to `out`, dim.
fn stamp(out: &mut Vec<u8>, now: &str) {
    out.extend_from_slice(DIM.as_bytes());
    out.extend_from_slice(now.as_bytes());
    out.extend_from_slice(PLAIN.as_bytes());
    out.push(b' ');
}

/// `keys`, as the terminal encodes what is typed, with `ending` for each Enter and at the end of each line pasted.
#[must_use]
pub fn with_ending(keys: &[u8], ending: LineEnding) -> Vec<u8> {
    let mut out = Vec::with_capacity(keys.len());
    for &byte in keys {
        if byte == b'\r' {
            out.extend_from_slice(ending.bytes());
        } else {
            out.push(byte);
        }
    }
    out
}

/// What the screen shows of `keys` for a device that sends nothing back: text, new lines, a character taken back. A key
/// that is no text, such as an arrow, shows nothing.
#[must_use]
pub fn echo(keys: &[u8]) -> Vec<u8> {
    if keys.first() == Some(&0x1b) {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(keys.len());
    for &byte in keys {
        match byte {
            b'\r' => out.extend_from_slice(b"\r\n"),
            0x08 | 0x7f => out.extend_from_slice(b"\x08 \x08"),
            b'\t' | 0x20..=0x7e | 0x80..=0xff => out.push(byte),
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Look, Screen, echo, with_ending};
    use crate::send::LineEnding;

    fn text(screen: &mut Screen, bytes: &[u8], now: &str) -> String {
        String::from_utf8(screen.text(bytes, now).into_owned()).expect("text")
    }

    #[test]
    fn bytes_go_through_as_they_came() {
        let mut screen = Screen::default();
        assert_eq!(*screen.text(b"\xff\x1b[31mred\r\n", "1"), *b"\xff\x1b[31mred\r\n");
    }

    #[test]
    fn each_line_gets_the_time_its_first_byte_came() {
        let mut screen = Screen::default();
        assert!(screen.set(Look { stamps: true, hex: false }).is_empty());
        assert_eq!(text(&mut screen, b"rea", "1"), "\x1b[2m1\x1b[22m rea");
        assert_eq!(text(&mut screen, b"dy\r\n", "2"), "dy\r\n", "the line goes on");
        assert_eq!(text(&mut screen, b"ok\n\n", "3"), "\x1b[2m3\x1b[22m ok\n\x1b[2m3\x1b[22m \n");
    }

    #[test]
    fn hex_stands_in_rows_of_sixteen_on_a_line_of_its_own() {
        let mut screen = Screen::default();
        let _plain = screen.text(b"$ ", "1");
        assert_eq!(screen.set(Look { stamps: false, hex: true }), b"\r\n");
        assert_eq!(text(&mut screen, b"\x00\xff", "1"), "00 ff ");
        let row = text(&mut screen, &[0x41; 15], "1");
        assert_eq!(row, format!("{}\r\n41 ", "41 ".repeat(14)));
        assert_eq!(screen.set(Look::default()), b"\r\n");
    }

    #[test]
    fn enter_sends_the_ending_chosen() {
        assert_eq!(with_ending(b"a\rb\r", LineEnding::CrLf), b"a\r\nb\r\n");
        assert_eq!(with_ending(b"a\r", LineEnding::Cr), b"a\r");
        assert_eq!(with_ending(b"a\r", LineEnding::None), b"a");
    }

    #[test]
    fn the_echo_shows_text_and_takes_back() {
        assert_eq!(echo("aµ\r".as_bytes()), "aµ\r\n".as_bytes());
        assert_eq!(echo(b"\x7f"), b"\x08 \x08");
        assert_eq!(echo(b"\x1b[A"), b"", "an arrow is no text");
        assert_eq!(echo(b"\x03"), b"");
    }
}
