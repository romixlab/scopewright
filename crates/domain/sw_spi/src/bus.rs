//! Calls on a device's SPI buses as the session sees them: which bus a path names, and a call with its answer as the
//! items of the bus's SPI track (SPI-3).

use crate::call::{DataArgsOwned, Method, OpsArgsOwned, answer};
use crate::{SPI_CRATE, SPI_TRAIT};
use sw_items::spi::{BitsError, SPI_ERROR_MAX, SPI_WORDS_MAX, SpiOrigin, SpiOutcomeOwned, SpiPart, SpiTransferOwned, SpiWord};
use ww_api::prelude::*;
use ww_self::{ApiBundleOwned, ApiItemOwned};
use ww_si::units::Bit;
use ww_si::{Bytes, Count, Nanos};
use ww_spi::SpiOpOwned;

/// The word size of a bus whose configuration nobody read: what `ww_spi` carries is bytes.
pub const BYTE_WORD: Count<Bit, u8> = Count::new(8);

/// A call on an SPI bus of a device that its track has to know of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusCall {
    /// The bus's path in the device's API: "spi\[0\]".
    pub bus: String,
    /// What it does.
    pub does: Does,
}

/// What a call on a bus does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// It moves bytes, so it is a transfer.
    Moves(Method),
    /// `configure`: it makes no transfer, and its answer tells the size of a word.
    Configures,
}

/// The SPI call the item path `path` of `model` names; `None` for a path to anything else, and for a call that neither moves
/// bytes nor configures the bus.
#[must_use]
pub fn bus_call(model: &ApiBundleOwned, path: &[u32]) -> Option<BusCall> {
    let mut bus = model.item_chain(path)?;
    let (item, index) = bus.pop()?;
    let level = bus.last()?.0.get_as_level(model).ok()?;
    let is_spi = level.trait_name == SPI_TRAIT && model.crate_name(level.crate_idx.0).is_ok_and(|krate| krate == SPI_CRATE);
    if !is_spi || index.is_some() {
        return None;
    }
    let does = match item.ident.as_str() {
        "configure" => Does::Configures,
        name => Does::Moves(Method::named(name)?),
    };
    Some(BusCall { bus: path_text(&bus), does })
}

/// The path of the items `chain` as text: "spi\[0\]".
fn path_text(chain: &[(&ApiItemOwned, Option<u32>)]) -> String {
    let mut text = String::new();
    for (item, index) in chain {
        if !text.is_empty() {
            text.push('.');
        }
        text.push_str(&item.ident);
        if let Some(index) = index {
            text.extend(["[", index.to_string().as_str(), "]"]);
        }
    }
    text
}

/// What one operation of a call clocks.
enum Piece {
    /// Bytes out; what comes back is dropped.
    Out(Vec<u8>),
    /// Bytes in; what goes out is not told.
    In(Bytes<u16>),
    /// Bytes out, and as many in.
    Both(Vec<u8>),
}

impl Piece {
    /// The bytes it sends; none for a read.
    fn out(&self) -> &[u8] {
        match self {
            Self::Out(data) | Self::Both(data) => data,
            Self::In(_) => &[],
        }
    }

    /// How many bytes of the answer are its own.
    fn reads(&self) -> usize {
        match self {
            Self::Out(_) => 0,
            Self::In(len) => usize::from(len.get()),
            Self::Both(data) => data.len(),
        }
    }
}

/// A call of `method` with the argument bytes `args`, on a bus with words of `word` bits, answered with bytes or with the text
/// of the error it failed with, over `start..end`: the items of its bus's track, several for more than [SPI_WORDS_MAX] words.
/// `None` for bytes that are no call of `method`.
#[must_use]
pub fn transcribe(
    (method, args): (Method, &[u8]),
    word: Count<Bit, u8>,
    answered: Result<&[u8], &str>,
    (start, end): (Nanos<i64>, Nanos<i64>),
) -> Option<Vec<SpiTransferOwned>> {
    let pieces = pieces(method, args)?;
    let (read, outcome) = read_back(method, &pieces, answered);
    // bytes that make no whole words of the size are told as what they are
    let (word, words) = match words(&pieces, &read, word) {
        Ok(words) => (word, words),
        Err(BitsError::Word(_) | BitsError::Uneven) => (BYTE_WORD, words(&pieces, &read, BYTE_WORD).ok()?),
    };
    let mut parts: Vec<Vec<SpiWord>> = words.chunks(SPI_WORDS_MAX).map(<[SpiWord]>::to_vec).collect();
    if parts.is_empty() {
        parts.push(Vec::new());
    }
    let count = parts.len();
    let item = |(at, words): (usize, Vec<SpiWord>)| {
        let is_last = at + 1 == count;
        let part = match (at, is_last) {
            (0, true) => SpiPart::Whole,
            (0, false) => SpiPart::First,
            (_, false) => SpiPart::Middle,
            (_, true) => SpiPart::Last,
        };
        Some(SpiTransferOwned {
            start,
            end,
            word,
            origin: SpiOrigin::Sent,
            part,
            outcome: if is_last { outcome.clone() } else { SpiOutcomeOwned::Done },
            words: MaxLen::new(words).ok()?,
        })
    };
    parts.into_iter().enumerate().map(item).collect()
}

/// The operations of a call of `method` with the argument bytes `args`; `None` for bytes that are no such call or hold an
/// operation of a later version. A delay clocks nothing.
fn pieces(method: Method, args: &[u8]) -> Option<Vec<Piece>> {
    let data = || Some(DataArgsOwned::from_ww_bytes_owned(args).ok()?.data.into_inner());
    match method {
        Method::Transfer => Some(vec![Piece::Both(data()?)]),
        Method::Write => Some(vec![Piece::Out(data()?)]),
        Method::Transaction => {
            let mut pieces = Vec::new();
            for op in OpsArgsOwned::from_ww_bytes_owned(args).ok()?.ops.into_inner() {
                match op {
                    SpiOpOwned::Write(data) => pieces.push(Piece::Out(data.into_inner())),
                    SpiOpOwned::Read(len) => pieces.push(Piece::In(len)),
                    SpiOpOwned::Transfer(data) => pieces.push(Piece::Both(data.into_inner())),
                    SpiOpOwned::Delay(_) => {}
                    SpiOpOwned::Unknown(_) => return None,
                }
            }
            Some(pieces)
        }
    }
}

/// The bytes the device answered to the call of `pieces`, and how the call ended.
fn read_back(method: Method, pieces: &[Piece], answered: Result<&[u8], &str>) -> (Vec<u8>, SpiOutcomeOwned) {
    let bytes = match answered {
        Ok(bytes) => bytes,
        Err(error) => return (Vec::new(), failed(error)),
    };
    let read = match answer(method, bytes) {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => return (Vec::new(), failed(&error.to_string())),
        Err(garbled) => return (Vec::new(), failed(&garbled.to_string())),
    };
    let asked: usize = pieces.iter().map(Piece::reads).sum();
    let outcome = match read.len() {
        len if len < asked => SpiOutcomeOwned::Cut,
        len if len > asked => failed(&format!("the device answered {len} bytes where {asked} were asked for")),
        _ => SpiOutcomeOwned::Done,
    };
    (read, outcome)
}

/// The words of `bits` bits that `pieces` clocked, with the bytes `read` of the answer at the words that read them.
fn words(pieces: &[Piece], read: &[u8], bits: Count<Bit, u8>) -> Result<Vec<SpiWord>, BitsError> {
    let mut words = Vec::new();
    let mut rest = read;
    for piece in pieces {
        let (taken, after) = rest.split_at(piece.reads().min(rest.len()));
        rest = after;
        let back = SpiWord::of_bytes(bits, &[], taken)?;
        let mut sent = SpiWord::of_bytes(bits, piece.out(), &[])?;
        if sent.is_empty() {
            words.extend(back);
            continue;
        }
        for (word, back) in sent.iter_mut().zip(back) {
            word.miso = back.miso;
        }
        words.append(&mut sent);
    }
    Ok(words)
}

/// The outcome of a call that failed with the error text `error`, cut to [SPI_ERROR_MAX].
fn failed(error: &str) -> SpiOutcomeOwned {
    let cut = &error[..error.floor_char_boundary(SPI_ERROR_MAX)];
    SpiOutcomeOwned::Failed { error: MaxLen::new(cut.to_owned()).expect("cut to its limit") }
}

#[cfg(test)]
mod tests {
    use super::{BYTE_WORD, transcribe};
    use crate::call::{Args, DATA_MAX, Method};
    use sw_items::spi::{SpiOrigin, SpiOutcomeOwned, SpiPart, SpiTransferOwned};
    use ww_api::prelude::*;
    use ww_si::units::Bit;
    use ww_si::{Bytes, Count, Nanos};
    use ww_spi::{Second, SpiError, SpiOpOwned};

    const SPAN: (Nanos<i64>, Nanos<i64>) = (Nanos::new(10), Nanos::new(20));

    fn data(bytes: &[u8]) -> MaxLen<Vec<u8>, DATA_MAX> {
        MaxLen::new(bytes.to_vec()).expect("short")
    }

    fn read(bytes: &[u8]) -> Vec<u8> {
        Ok::<_, SpiError>(data(bytes)).to_ww_bytes_owned().expect("serializes")
    }

    /// A transfer of `out` on a bus with words of `word` bits, answered with `back`.
    fn transfer(word: Count<Bit, u8>, out: &[u8], back: &[u8]) -> SpiTransferOwned {
        let args = Args::Data(data(out)).into_bytes().expect("serializes");
        let items = transcribe((Method::Transfer, &args), word, Ok(&read(back)), SPAN).expect("a call");
        let [item] = items.try_into().expect("one item");
        item
    }

    fn transaction(ops: Vec<SpiOpOwned>, answered: Result<&[u8], &str>) -> Vec<SpiTransferOwned> {
        let args = Args::Ops(MaxLen::new(ops).expect("few")).into_bytes().expect("serializes");
        transcribe((Method::Transaction, &args), BYTE_WORD, answered, SPAN).expect("a call")
    }

    #[test]
    fn a_transfer_holds_both_sides() {
        let item = transfer(BYTE_WORD, &[0x9F, 0], &[0xFF, 0xEF]);
        assert_eq!(item.line(), "out 9F 00, in FF EF");
        assert_eq!((item.start, item.end), SPAN);
        assert_eq!((item.origin, item.part, item.word), (SpiOrigin::Sent, SpiPart::Whole, BYTE_WORD));
    }

    #[test]
    fn a_read_of_a_transaction_has_no_word_out_and_a_delay_none_at_all() {
        let ops = vec![
            SpiOpOwned::Write(data(&[3])),
            SpiOpOwned::Delay(Second::micro(5_u8)),
            SpiOpOwned::Read(Bytes::new(2)),
            SpiOpOwned::Transfer(data(&[7])),
        ];
        let items = transaction(ops, Ok(&read(&[0xA, 0xB, 0xC])));
        let sides: Vec<_> = items[0]
            .words
            .iter()
            .map(|word| (word.mosi.map(|bits| bits.value), word.miso.map(|bits| bits.value)))
            .collect();
        assert_eq!(sides, [(Some(3), None), (None, Some(0xA)), (None, Some(0xB)), (Some(7), Some(0xC))]);
        assert_eq!(items[0].outcome, SpiOutcomeOwned::Done);
    }

    #[test]
    fn wide_words_are_kept_whole_and_bytes_that_make_none_as_bytes() {
        let wide = Count::new(16);
        let item = transfer(wide, &[0x34, 0x12], &[0x78, 0x56]);
        assert_eq!((item.word, item.line().as_str()), (wide, "out 1234, in 5678"));
        assert_eq!(transfer(wide, &[1, 2, 3], &[4, 5, 6]).word, BYTE_WORD, "three bytes are no words of 16 bits");
        assert_eq!(transfer(Count::new(0), &[1], &[2]).word, BYTE_WORD, "no word has 0 bits");
    }

    #[test]
    fn a_failed_call_keeps_what_was_sent_and_the_error() {
        let args = Args::Data(data(&[6])).into_bytes().expect("serializes");
        let refused = Err::<(), _>(SpiError::BufferTooBig).to_ww_bytes_owned().expect("serializes");
        let long = "é".repeat(100);
        for (answered, told) in [
            (Ok(refused.as_slice()), SpiError::BufferTooBig.to_string()),
            (Err(long.as_str()), "é".repeat(64)),
        ] {
            let items = transcribe((Method::Write, &args), BYTE_WORD, answered, SPAN).expect("a call");
            assert_eq!(items[0].line(), format!("out 06: failed: {told}"));
        }
    }

    #[test]
    fn an_answer_of_another_length_is_told() {
        let short = transfer(BYTE_WORD, &[1, 2], &[9]);
        assert_eq!(short.outcome, SpiOutcomeOwned::Cut);
        assert_eq!((short.words[0].miso.map(|bits| bits.value), short.words[1].miso), (Some(9), None));
        assert!(matches!(transfer(BYTE_WORD, &[1], &[9, 9]).outcome, SpiOutcomeOwned::Failed { .. }));
    }

    #[test]
    fn a_long_transaction_goes_on_in_the_next_item() {
        let ops = vec![SpiOpOwned::Write(data(&[1; DATA_MAX])); 3];
        let items = transaction(ops, Err("gone"));
        let parts: Vec<_> = items
            .iter()
            .map(|item| (item.part, item.words.len(), item.outcome == SpiOutcomeOwned::Done))
            .collect();
        assert_eq!(
            parts,
            [
                (SpiPart::First, 512, true),
                (SpiPart::Middle, 512, true),
                (SpiPart::Last, 512, false)
            ]
        );
    }

    #[test]
    fn bytes_that_are_no_call_make_no_item_and_an_empty_one_makes_one() {
        assert!(transcribe((Method::Transaction, &[0xFF]), BYTE_WORD, Err("x"), SPAN).is_none());
        assert_eq!(transfer(BYTE_WORD, &[], &[]).line(), "no words");
    }
}
