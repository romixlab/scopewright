//! The changes of a signal as a block has them, and its value at the start of a block.

use super::names::ANY_WIDTH;
use crate::Levels;
use crate::bytes::{Cursor, Fault};
use crate::counts::Counts;
use crate::keep::Value;
use crate::signals::{Kind, count};
use sw_items::wave::WAVE_TEXT_MAX;
use ww_si::units::Bit;
use ww_si::{Bytes, Count};

/// The letters of the levels of a single bit that are neither 0 nor 1.
const LETTERS: [u8; 8] = *b"xzhuwl-?";
/// The bytes of a real number.
const REAL: usize = 8;

/// A signal that is taken in.
#[derive(Debug, Clone, Copy)]
pub(super) struct Wanted {
    /// The place of its width.
    pub(super) place: u32,
    /// Its place among the signals taken in.
    pub(super) signal: usize,
    pub(super) kind: Kind,
    /// How its values are written: so many bits, 0 for a real number, [ANY_WIDTH] for texts.
    pub(super) width: u32,
}

/// The changes of a signal that are not handed over yet.
#[derive(Debug)]
pub(super) struct Lane {
    pub(super) wanted: Wanted,
    /// The place of its changes among those of the block, and how much of them is read.
    pub(super) wave: usize,
    at: usize,
    /// The place of the time of the next one.
    time: u64,
    /// What stands before its value.
    head: u64,
}

impl Lane {
    /// Before the first change.
    pub(super) fn new(wanted: Wanted, wave: usize) -> Self {
        Self { wanted, wave, at: 0, time: 0, head: 0 }
    }

    /// Goes to the next change in `wave`. The place of its time; `None` behind the last one.
    pub(super) fn next(&mut self, wave: &[u8]) -> Result<Option<u64>, Fault> {
        let mut cursor = Cursor::new(wave.get(self.at..).unwrap_or_default());
        if cursor.is_empty() {
            return Ok(None);
        }
        self.head = cursor.varint()?;
        self.pass(&cursor);
        // how many bits of it stand before the time
        let value: Count<Bit, u32> = match (self.wanted.width, self.head & 1) {
            (1, 0) => Count::new(2),
            (1, _) => Count::new(4),
            _ => Count::new(1),
        };
        self.time = self.time.checked_add(self.head >> value.get()).ok_or(Fault::Damaged)?;
        Ok(Some(self.time))
    }

    /// The value of the change it stands at; `None` where that cannot be shown, which is counted.
    pub(super) fn value(&mut self, wave: &[u8], is_big: bool, counts: &mut Counts) -> Result<Option<Value>, Fault> {
        let mut cursor = Cursor::new(wave.get(self.at..).unwrap_or_default());
        let value = match self.wanted.width {
            0 => return self.real((&mut cursor, is_big), counts),
            1 => self.bit(),
            ANY_WIDTH => {
                let length = Bytes::new(cursor.varint()?);
                Some(Value::Text(text(cursor.take(length)?, counts)))
            }
            width => self.row(&mut cursor, width)?,
        };
        self.pass(&cursor);
        if value.is_none() {
            count(&mut counts.damaged);
        }
        Ok(value)
    }

    /// Goes on behind what `cursor` has read.
    fn pass(&mut self, cursor: &Cursor<'_>) {
        // it reads what is in memory
        self.at = self.at.saturating_add(usize::try_from(cursor.at().get()).unwrap_or(usize::MAX));
    }

    /// Whether a value is written with a letter for each bit, and not as its bits.
    fn is_written_out(&self) -> bool {
        self.head & 1 == 1
    }

    /// The value of a single bit, which stands beside its time.
    fn bit(&self) -> Option<Value> {
        let digit = if self.is_written_out() {
            LETTERS.get((self.head >> 1) as usize & 7)
        } else if self.head & 2 == 0 {
            Some(&b'0')
        } else {
            Some(&b'1')
        };
        shown(self.wanted.kind, digit.map_or(&[][..], core::slice::from_ref))
    }

    /// The value of a row of bits of this `width`, which comes next.
    fn row(&self, cursor: &mut Cursor<'_>, width: u32) -> Result<Option<Value>, Fault> {
        if self.is_written_out() {
            return Ok(shown(self.wanted.kind, cursor.take(Bytes::new(u64::from(width)))?));
        }
        let packed = cursor.take(Bytes::new(u64::from(width.div_ceil(8))))?;
        // the highest bit stands first, and an event needs none of them
        let places = if self.wanted.kind == Kind::Event { 0 } else { width as usize };
        let digit = |place: usize| b'0' + ((packed.get(place / 8).copied().unwrap_or(0) >> (7 - place % 8)) & 1);
        Ok(shown(self.wanted.kind, &(0..places).map(digit).collect::<Vec<u8>>()))
    }

    /// The real number that comes next. It has no bits that are packed.
    fn real(&mut self, (cursor, is_big): (&mut Cursor<'_>, bool), counts: &mut Counts) -> Result<Option<Value>, Fault> {
        if !self.is_written_out() {
            return Err(Fault::Damaged);
        }
        let number = real(cursor.array()?, is_big);
        self.pass(cursor);
        if !number.is_finite() {
            count(&mut counts.not_finite);
            return Ok(None);
        }
        Ok(Some(Value::Number(number)))
    }
}

fn real(bytes: [u8; REAL], is_big: bool) -> f64 {
    if is_big {
        f64::from_be_bytes(bytes)
    } else {
        f64::from_le_bytes(bytes)
    }
}

/// The value that `digits` write for a signal of this `kind`.
fn shown(kind: Kind, digits: &[u8]) -> Option<Value> {
    match kind {
        Kind::Levels(width) => Levels::of(digits, width).map(|(levels, _)| Value::Levels(levels)),
        Kind::Event => Some(Value::Event),
        Kind::Number | Kind::Text => None,
    }
}

/// The text of `bytes`, cut to the longest.
fn text(bytes: &[u8], counts: &mut Counts) -> String {
    // a letter has at least a byte, and one of several bytes may be cut
    let some = bytes.get(..WAVE_TEXT_MAX + char::MAX_LEN_UTF8).unwrap_or(bytes);
    let mut text = String::from_utf8_lossy(some).into_owned();
    if text.len() > WAVE_TEXT_MAX {
        count(&mut counts.cut);
        text.truncate(text.floor_char_boundary(WAVE_TEXT_MAX));
    }
    text
}

/// The value of each of the `wanted` signals, which stand in the order of their places, in the values `all` at the start of a
/// block: those of `signals` signals with these `widths`. One that says nothing is left out.
pub(super) fn at_start(all: &[u8], (widths, signals): (&[u32], u64), wanted: &[Wanted], is_big: bool) -> Vec<(u32, usize, Value)> {
    let mut values = Vec::new();
    let mut wanted = wanted.iter().peekable();
    let mut cursor = Cursor::new(all);
    let signals = usize::try_from(signals).unwrap_or(usize::MAX);
    for (place, width) in (0_u32..).zip(widths.iter().take(signals)) {
        let length = match *width {
            0 => REAL as u64,
            // texts have no value before their first change
            ANY_WIDTH => 0,
            width => u64::from(width),
        };
        let Ok(bytes) = cursor.take(Bytes::new(length)) else { break };
        let Some(wanted) = wanted.next_if(|wanted| wanted.place == place) else {
            continue;
        };
        let value = match wanted.kind {
            Kind::Levels(_) => shown(wanted.kind, bytes),
            Kind::Number => bytes
                .try_into()
                .ok()
                .map(|bytes| real(bytes, is_big))
                .filter(|number| number.is_finite())
                .map(Value::Number),
            Kind::Text | Kind::Event => None,
        };
        values.extend(value.map(|value| (place, wanted.signal, value)));
    }
    values
}

#[cfg(test)]
mod tests {
    use super::{ANY_WIDTH, Counts, Kind, Lane, Levels, Value, Wanted, at_start};
    use sw_items::wave::WaveWidth;

    fn bits(width: u32) -> Wanted {
        Wanted {
            place: 0,
            signal: 0,
            kind: Kind::Levels(WaveWidth::new(width)),
            width,
        }
    }

    fn levels(digits: &[u8]) -> Value {
        let width = WaveWidth::new(u32::try_from(digits.len()).expect("short"));
        Value::Levels(Levels::of(digits, width).expect("levels").0)
    }

    /// The changes in `wave`, each with the place of its time.
    fn read(wanted: Wanted, wave: &[u8]) -> (Vec<(u64, Value)>, Counts) {
        let (mut lane, mut counts, mut changes) = (Lane::new(wanted, 0), Counts::default(), Vec::new());
        while let Some(time) = lane.next(wave).expect("it reads") {
            changes.extend(lane.value(wave, false, &mut counts).expect("it reads").map(|value| (time, value)));
        }
        (changes, counts)
    }

    #[test]
    fn a_bit_has_its_value_beside_its_time() {
        let (changes, counts) = read(bits(1), &[0b10, 3 << 2, (2 << 4) | (1 << 1) | 1, (1 << 4) | (7 << 1) | 1]);
        assert_eq!(changes, [(0, levels(b"1")), (3, levels(b"0")), (5, levels(b"z"))]);
        assert_eq!(counts.damaged.get(), 1, "the last letter is no level");
    }

    #[test]
    fn several_bits_are_packed_or_written_out() {
        let wave = [&[2 << 1, 0b1010_0101, 0b1000_0000, (1 << 1) | 1][..], b"01xzhuwl-"].concat();
        let (changes, _) = read(bits(9), &wave);
        assert_eq!(changes, [(2, levels(b"101001011")), (3, levels(b"01xzhuwl-"))]);
    }

    #[test]
    fn numbers_and_texts_stand_as_they_are() {
        let number = Wanted { kind: Kind::Number, width: 0, ..bits(1) };
        let wave = [&[1][..], &1.5_f64.to_le_bytes(), &[3], &f64::NAN.to_le_bytes()].concat();
        let (changes, counts) = read(number, &wave);
        assert_eq!((changes, counts.not_finite.get()), (vec![(0, Value::Number(1.5))], 1));
        let text = Wanted { kind: Kind::Text, width: ANY_WIDTH, ..bits(1) };
        let (changes, _) = read(text, b"\x04\x03run\x02\x00");
        assert_eq!(changes, [(2, Value::Text("run".to_owned())), (3, Value::Text(String::new()))]);
    }

    #[test]
    fn a_change_that_is_cut_is_a_fault() {
        for (wanted, wave) in [
            (bits(9), &[2][..]),
            (bits(1), &[0x80][..]),
            (Wanted { width: 0, ..bits(1) }, &[2, 0, 0, 0, 0, 0, 0, 0, 0][..]),
        ] {
            let mut lane = Lane::new(wanted, 0);
            let read = lane.next(wave).and_then(|_| lane.value(wave, false, &mut Counts::default()));
            assert!(read.is_err(), "{wave:?}");
        }
    }

    #[test]
    fn the_values_at_the_start_stand_one_behind_the_other() {
        let all = [&b"x"[..], &2.5_f64.to_be_bytes(), b"01"].concat();
        let widths = [1, 0, ANY_WIDTH, 2, 1];
        let wanted = [
            Wanted { place: 1, signal: 4, kind: Kind::Number, width: 0 },
            Wanted { place: 3, signal: 5, ..bits(2) },
            Wanted { place: 4, signal: 6, ..bits(1) },
        ];
        let values = at_start(&all, (&widths, 5), &wanted, true);
        assert_eq!(values, [(1, 4, Value::Number(2.5)), (3, 5, levels(b"01"))]);
        assert!(at_start(&all, (&widths, 1), &wanted, true).is_empty(), "only the first signal has a value");
    }
}
