//! The lines of Vector's ASC: a head with the date, the base of the numbers and what the times count from, then a line per
//! event, `time channel id direction d length data`, and `time CANFD channel ...` for CAN FD.
//!
//! The date is of the zone of the PC that wrote it, which the file does not name. Lines of other events, such as statistics
//! and the triggers, tell nothing of a frame.

use super::{BUS_NAME_MAX, BusFault, Event, LINE_MAX, LineFault, LogLines, Logged, UNSPECIFIC, frame_of, is_too_long, seconds, words};
use ww_api::prelude::U4;
use ww_can_bus::{CanId, Direction, FrameKind, ProtocolError};
use ww_si::Nanos;

/// Most channels whose names are kept.
const NAMES_MAX: usize = 64;
/// Most words of a date: the day of the week, month, day, time, half of the day, year.
const DATE_WORDS_MAX: usize = 6;
/// The months as a date begins them, in English and in German, with their numbers.
const MONTHS: [(&str, &str); 17] = [
    ("jan", "01"),
    ("feb", "02"),
    ("mar", "03"),
    ("mrz", "03"),
    ("mär", "03"),
    ("apr", "04"),
    ("may", "05"),
    ("mai", "05"),
    ("jun", "06"),
    ("jul", "07"),
    ("aug", "08"),
    ("sep", "09"),
    ("oct", "10"),
    ("okt", "10"),
    ("nov", "11"),
    ("dec", "12"),
    ("dez", "12"),
];

/// The word of an error frame.
const ERROR_FRAME: &[u8] = b"ErrorFrame";
/// Flags at the end of a CAN FD line: a remote frame, and a frame that is CAN FD at all.
const REMOTE_FLAG: u32 = 0x0010;
const FD_FLAG: u32 = 0x1000;
/// Highest length code that is a length.
const CLASSIC_MAX: u8 = 8;
/// Bits of the code an error frame may have (ECC): the kind above the direction.
const CODE_DIGITS: usize = 8;
const CODE_KIND_SHIFT: u32 = 6;
const CODE_RECEIVING: u32 = 0x20;

/// Reads the lines of an ASC file. The head says how to read those after it, so they come in their order.
#[derive(Debug, Clone, Default)]
pub struct Asc {
    /// Identifiers and data are written in base 10, else in 16.
    is_decimal: bool,
    /// Each time counts from the line before, else from the start of the log.
    is_relative: bool,
    /// The time of the last line that has one.
    last: Option<Nanos<i64>>,
    date: Option<String>,
    /// The names comments give the channels, as the app's own export writes them.
    names: Vec<(String, String)>,
}

impl LogLines for Asc {
    fn line(&mut self, line: &[u8]) -> Result<Option<Logged>, LineFault> {
        let mut words = words(line);
        let Some(first) = words.next() else { return Ok(None) };
        if !first.first().is_some_and(u8::is_ascii_digit) {
            self.head(line);
            return Ok(None);
        }
        // the time counts whatever the line tells: relative ones add up over every line
        let at = seconds(first).and_then(|time| self.at(time)).ok_or(LineFault::Time)?;
        if is_too_long(line) {
            return Err(LineFault::TooLong);
        }
        let radix = if self.is_decimal { 10 } else { 16 };
        let Some((channel, event)) = event_of(radix, &mut words)? else {
            return Ok(None);
        };
        Ok(Some(Logged { at, bus: self.bus(channel)?, event }))
    }

    fn date(&self) -> Option<&str> {
        self.date.as_deref()
    }
}

impl Asc {
    /// When the line that says `time` was, since the start of the log.
    fn at(&mut self, time: Nanos<i64>) -> Option<Nanos<i64>> {
        let at = match self.last {
            Some(last) if self.is_relative => last.checked_add(time)?,
            _ => time,
        };
        self.last = Some(at);
        Some(at)
    }

    /// Takes in a line that begins with no time: of the head, a comment or a trigger.
    fn head(&mut self, line: &[u8]) {
        let line = line.get(..LINE_MAX.get() as usize).unwrap_or(line);
        // the names of days and months may be in the writer's code page
        let text = String::from_utf8_lossy(line);
        let mut words = text.split_whitespace();
        match words.next() {
            Some("date") if self.date.is_none() => self.date = date_of(words),
            Some("base") => {
                self.is_decimal = words.next() == Some("dec");
                self.is_relative = words.any(|word| word == "relative");
            }
            Some("//") => self.name(&text),
            _ => {}
        }
    }

    /// Keeps the name that the comment `// Channel 1: can0` gives a channel, unless it could be taken for another one.
    fn name(&mut self, comment: &str) {
        let said = comment.trim().strip_prefix("//").and_then(|said| said.trim_start().strip_prefix("Channel "));
        let Some((channel, name)) = said.and_then(|said| said.split_once(": ")) else {
            return;
        };
        let name = name.trim();
        let is_name = !name.is_empty() && name.len() <= BUS_NAME_MAX.get() as usize && !is_channel(name.as_bytes());
        let is_taken = self.names.iter().any(|(of, taken)| of == channel || taken == name);
        if is_name && !is_taken && is_channel(channel.as_bytes()) && self.names.len() < NAMES_MAX {
            self.names.push((channel.to_owned(), name.to_owned()));
        }
    }

    /// The bus that is `channel`: by its name where the log gives one.
    fn bus(&self, channel: &[u8]) -> Result<String, LineFault> {
        let channel = str::from_utf8(channel).ok().filter(|channel| channel.len() <= BUS_NAME_MAX.get() as usize);
        let channel = channel.ok_or(LineFault::Bus)?;
        let named = self.names.iter().find(|(of, _)| of == channel);
        Ok(named.map_or(channel, |(_, name)| name.as_str()).to_owned())
    }
}

/// The date that `words` write, `Wed Dec 30 10:00:00.250 2026` with `am` or `pm` or without, as `2026-12-30 10:00:00.250`.
fn date_of<'a>(words: impl Iterator<Item = &'a str>) -> Option<String> {
    let words: Vec<&str> = words.take(DATE_WORDS_MAX + 1).collect();
    let (month, day, time, half, year) = match *words.as_slice() {
        [_, month, day, time, year] => (month, day, time, None, year),
        [_, month, day, time, half, year] => (month, day, time, Some(half.to_lowercase()), year),
        _ => return None,
    };
    // a letter of another code page does not read
    let begins = month.to_lowercase().replace(char::REPLACEMENT_CHARACTER, "ä");
    let (_, month) = MONTHS.iter().find(|(name, _)| begins.starts_with(name))?;
    let (hour, rest) = time.split_once(':')?;
    let hour: u8 = hour.parse().ok().filter(|hour| *hour < 24)?;
    let hour = match half.as_deref() {
        None => hour,
        Some("am") => hour % 12,
        Some("pm") => hour % 12 + 12,
        Some(_) => return None,
    };
    Some(format!("{year}-{month}-{day:0>2} {hour:02}:{rest}"))
}

/// Whether `word` is the number of a channel.
fn is_channel(word: &[u8]) -> bool {
    !word.is_empty() && word.iter().all(u8::is_ascii_digit)
}

/// The number that `word` writes in base `radix`, in digits alone.
fn number(word: &[u8], radix: u32) -> Option<u32> {
    let text = str::from_utf8(word).ok()?;
    let is_digits = text.chars().all(|digit| digit.is_digit(radix));
    if is_digits { u32::from_str_radix(text, radix).ok() } else { None }
}

/// The channel and what is told of it, by the `words` after the time; `None` for an event that is not of a frame.
fn event_of<'l>(radix: u32, words: &mut impl Iterator<Item = &'l [u8]>) -> Result<Option<(&'l [u8], Event)>, LineFault> {
    let Some((channel, is_fd)) = channel_of(words) else {
        return Ok(None);
    };
    // the identifier and the direction change places in a line of CAN FD, and either may be an error frame's word
    let (Some(first), second) = (words.next(), words.next()) else {
        return Ok(None);
    };
    if first == ERROR_FRAME || (is_fd && second == Some(ERROR_FRAME)) {
        return Ok(Some((channel, error_frame(second, words))));
    }
    let Some(second) = second else { return Ok(None) };
    let (id, direction) = if is_fd { (second, first) } else { (first, second) };
    let Some(is_sent) = is_sent(direction) else { return Ok(None) };
    let id = id_of(id, radix).ok_or(LineFault::Identifier)?;
    let (kind, data) = if is_fd { fd(radix, words) } else { classic(radix, words) }.ok_or(LineFault::Data)?;
    let frame = frame_of(id, kind, data)?;
    Ok(Some((channel, Event::Frame { frame, is_sent })))
}

/// The channel of a line, by the `words` after the time, and whether the line is one of CAN FD.
fn channel_of<'l>(words: &mut impl Iterator<Item = &'l [u8]>) -> Option<(&'l [u8], bool)> {
    let first = words.next()?;
    let is_fd = first == b"CANFD";
    let channel = if is_fd { words.next()? } else { first };
    is_channel(channel).then_some((channel, is_fd))
}

/// Whether the writer of the log sent the frame of this `direction`; `None` for a line that is of no frame on the bus.
fn is_sent(direction: &[u8]) -> Option<bool> {
    match direction {
        b"Rx" => Some(false),
        b"Tx" => Some(true),
        // `TxRq` asks for a frame that has a line of its own once it is sent
        _ => None,
    }
}

/// The identifier that `word` writes, one of 29 bits with an `x` after it.
fn id_of(word: &[u8], radix: u32) -> Option<CanId> {
    match word.strip_suffix(b"x") {
        Some(digits) => CanId::extended(number(digits, radix)?),
        None => CanId::standard(u16::try_from(number(word, radix)?).ok()?),
    }
}

/// The kind and the data of a classic frame, by the `words` after its direction: `d 2 AA BB`, `r`, `r 4`.
fn classic<'a>(radix: u32, words: &mut impl Iterator<Item = &'a [u8]>) -> Option<(FrameKind, Vec<u8>)> {
    let is_remote = match words.next()? {
        b"d" => false,
        b"r" => true,
        _ => return None,
    };
    let word = words.next();
    if is_remote {
        return Some((FrameKind::Remote { len: remote_length(word, radix)? }, Vec::new()));
    }
    let (kind, len) = by_code(code_of(word?, radix)?);
    Some((kind, bytes(words, len, radix)?))
}

/// The length a remote frame asks for, by the `word` after its `r`: 0 where the line does not say.
fn remote_length(word: Option<&[u8]>, radix: u32) -> Option<U4> {
    match word {
        // what follows the frame in some versions
        None | Some(b"Length" | b"BitCount") => U4::new(0),
        Some(word) => code_of(word, radix),
    }
}

/// The length code that `word` writes in base `radix`.
fn code_of(word: &[u8], radix: u32) -> Option<U4> {
    U4::new(u8::try_from(number(word, radix)?).ok()?)
}

/// The kind of a classic frame with data by its length code, and how many bytes it has.
fn by_code(code: U4) -> (FrameKind, usize) {
    if code.value() > CLASSIC_MAX {
        (FrameKind::DataLongDlc { dlc: code }, CLASSIC_MAX.into())
    } else {
        (FrameKind::Data, code.value().into())
    }
}

/// The kind and the data of a frame in a line of CAN FD, by the `words` after its identifier: a name or none, whether the
/// data goes faster, whether the sender is passive, the length code, the length, the data, two numbers, the flags.
fn fd<'a>(radix: u32, words: &mut impl Iterator<Item = &'a [u8]>) -> Option<(FrameKind, Vec<u8>)> {
    let (brs, esi) = switches(words)?;
    let code = code_of(words.next()?, 16)?;
    let len = usize::try_from(number(words.next()?, 10)?).ok()?;
    let data = bytes(words, len, radix)?;
    // a line that ends with its data has no flags to say it is a classic frame
    let flags = words.nth(2).and_then(|word| number(word, 16)).unwrap_or(FD_FLAG);
    let kind = if flags & FD_FLAG != 0 {
        FrameKind::Fd { brs, esi }
    } else if flags & REMOTE_FLAG != 0 {
        FrameKind::Remote { len: code }
    } else {
        by_code(code).0
    };
    Some((kind, data))
}

/// Whether the data of a CAN FD frame goes faster, and whether its sender is passive: two columns, after a name or none.
fn switches<'a>(words: &mut impl Iterator<Item = &'a [u8]>) -> Option<(bool, bool)> {
    let first = words.next()?;
    let brs = match flag(first) {
        Some(brs) => brs,
        None => flag(words.next()?)?,
    };
    Some((brs, flag(words.next()?)?))
}

/// A column that is 0 or 1.
const fn flag(word: &[u8]) -> Option<bool> {
    match word {
        [b'0'] => Some(false),
        [b'1'] => Some(true),
        _ => None,
    }
}

/// The next `len` of `words` as bytes; `None` when there are fewer.
fn bytes<'a>(words: &mut impl Iterator<Item = &'a [u8]>, len: usize, radix: u32) -> Option<Vec<u8>> {
    let byte = |word: &[u8]| u8::try_from(number(word, radix)?).ok();
    let data = words.take(len).map(byte).collect::<Option<Vec<u8>>>()?;
    (data.len() == len).then_some(data)
}

/// What an error frame tells, by the words after it: in some versions `ECC: 10100010`, the code of the controller.
fn error_frame<'l>(next: Option<&'l [u8]>, words: &mut impl Iterator<Item = &'l [u8]>) -> Event {
    let mut words = next.into_iter().chain(words);
    let code = words.find(|word| *word == b"ECC:").and_then(|_| words.next());
    let code = code.filter(|code| code.len() == CODE_DIGITS).and_then(|code| number(code, 2));
    let kind = match code.map(|code| code >> CODE_KIND_SHIFT) {
        Some(1) => ProtocolError::Form,
        Some(2) => ProtocolError::Stuff,
        _ => UNSPECIFIC,
    };
    let is_receiving = code.is_none_or(|code| code & CODE_RECEIVING != 0);
    Event::Fault(BusFault::error(kind, if is_receiving { Direction::Rx } else { Direction::Tx }))
}
