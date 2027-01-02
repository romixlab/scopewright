//! An SPI transfer and the notes of a decoder's lines as a person and an agent read them (SPI-1).

use sw_describe::{Decimals, Describe, Description, FieldDef, FieldValue, Holds, ItemKind};
use sw_items::ITEMS_CRATE;
use sw_items::lines::{LINE_NOTE_PATH, LineNoteOwned, LineNoteWhatOwned};
use sw_items::spi::{SPI_TRANSFER_PATH, SpiOutcomeOwned, SpiPart, SpiTransferOwned};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;

/// The fields, and what each means.
const MEANINGS: [(&str, &str); 4] = [
    ("out", "The words the controller sent, in hex; x for a digit with an unknown bit."),
    ("in", "The words the chip sent, in hex; x for a digit with an unknown bit."),
    ("words", "How many words the transfer holds each way."),
    ("whole", "Whether every bit is known and the transfer ended with chip select."),
];

/// Class of a transfer that is whole and known.
const TRANSFER_WHOLE: u8 = 0;
/// Class of a transfer whose end or bits are missing, unknown or doubtful.
const TRANSFER_DOUBTFUL: u8 = 1;
/// Class of a transfer the bus did not do.
const TRANSFER_FAILED: u8 = 2;

/// The fields of a transfer.
const TRANSFER_FIELDS: &[FieldDef] = &[
    FieldDef::text("out"),
    FieldDef::text("in"),
    FieldDef::integer("words", ""),
    FieldDef::flag("whole"),
];
/// The fields of a note.
const NOTE_FIELDS: &[FieldDef] = &[FieldDef::text("line"), FieldDef::integer("pulses", "")];

/// Tells an [SpiTransferOwned] in shrink_wrap bytes, wherever it comes from: decoded lines, a monitor or a call.
#[derive(Clone, Copy, Debug, Default)]
pub struct TransferDescriber;

impl Describe for TransferDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: SPI_TRANSFER_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(TRANSFER_FIELDS)
    }

    fn shortened(&self, payload: &[u8]) -> Vec<String> {
        let Ok(transfer) = SpiTransferOwned::from_ww_bytes_owned(payload) else {
            return Vec::new();
        };
        let (out, back) = (transfer.side_words(|word| word.mosi), transfer.side_words(|word| word.miso));
        crate::cut::shortened(&[("out", out), ("in", back)])
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "SPI transfers",
            hover: "Each transfer on the bus, from chip select asserted to released, with its words out and in.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let transfer = SpiTransferOwned::from_ww_bytes_owned(payload).ok()?;
        let words = transfer.words.len();
        let told = Description::new(transfer.line(), format!("{words} words"), class_of(&transfer));
        let mut told = told.titled("SPI transfer".to_owned()).like("transfer".to_owned());
        told = told.trouble(transfer.outcome != SpiOutcomeOwned::Done);
        for (name, text) in [
            ("out", transfer.side_text(|word| word.mosi)),
            ("in", transfer.side_text(|word| word.miso)),
        ] {
            if !text.is_empty() {
                told.row(name, text.clone()).main();
                told.text(name, text);
            }
        }
        if transfer.part != SpiPart::Whole {
            told.row("part", "one part of a long transfer".to_owned()).mark().main();
        }
        if transfer.outcome != SpiOutcomeOwned::Done {
            told.row("end", transfer.outcome.said()).mark().main();
        }
        let glitched = transfer.words.iter().filter(|word| word.glitched).count();
        if glitched > 0 {
            told.row("noise", format!("pulses were taken out inside {glitched} words")).mark().main();
        }
        if let Ok(value) = i64::try_from(words) {
            told.measured("words", FieldValue::Integer { value, unit: "".into() }, Decimals::Places(0)).key();
        }
        told.field("whole", FieldValue::Flag(class_of(&transfer) == TRANSFER_WHOLE));
        Some(told)
    }

    fn about(&self, name: &str) -> Option<&str> {
        sw_describe::meaning(&MEANINGS, name)
    }
}

fn class_of(transfer: &SpiTransferOwned) -> u8 {
    let is_unknown = |bits: Option<sw_items::spi::SpiBits>| bits.is_some_and(|bits| bits.unknown != 0);
    let is_doubtful = transfer
        .words
        .iter()
        .any(|word| word.is_unfinished(transfer.word) || word.glitched || is_unknown(word.mosi) || is_unknown(word.miso));
    match transfer.outcome {
        SpiOutcomeOwned::Failed { .. } => TRANSFER_FAILED,
        SpiOutcomeOwned::Done if !is_doubtful => TRANSFER_WHOLE,
        _ => TRANSFER_DOUBTFUL,
    }
}

/// Tells a [LineNoteOwned] in shrink_wrap bytes: pulses taken out, lines sampled too slowly, or words not read.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoteDescriber;

impl Describe for NoteDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: LINE_NOTE_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(NOTE_FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "notes on lines",
            hover: "What the filter took out of the lines before they were decoded, and whether they were sampled too slowly for their signal or for the filter.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let note = LineNoteOwned::from_ww_bytes_owned(payload).ok()?;
        match &note.what {
            LineNoteWhatOwned::TakenOut { line, pulses, shortest } => {
                let line = line.as_str();
                let text = format!("{line}: {} pulses shorter than {} ns taken out", pulses.get(), shortest.get());
                let mut told = Description::new(text, format!("{line} filtered"), 0);
                told.text("line", line.to_owned());
                if let Ok(value) = i64::try_from(pulses.get()) {
                    told.field("pulses", FieldValue::Integer { value, unit: "".into() });
                }
                Some(told)
            }
            LineNoteWhatOwned::TooSlow { sample, bit } => {
                let text = format!("sampled every {} ns, too slow for bits of {} ns", sample.get(), bit.get());
                Some(Description::new(text, "too slow".to_owned(), 1))
            }
            LineNoteWhatOwned::FilterIdle { shortest, sample } => {
                let text = format!("sampled every {} ns, so the filter of {} ns takes nothing out", sample.get(), shortest.get());
                Some(Description::new(text, "filter idle".to_owned(), 1))
            }
            LineNoteWhatOwned::NotRead { line, words } => {
                let line = line.as_str();
                let text = format!("{line}: {} words not read, as a level inside them is not known", words.get());
                let mut told = Description::new(text, format!("{line} not read"), 1);
                told.text("line", line.to_owned());
                Some(told)
            }
            _ => None,
        }
    }

    fn about(&self, name: &str) -> Option<&str> {
        match name {
            "line" => Some("The line, as its decoder names it."),
            "pulses" => Some("How many pulses the filter took out."),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_items::spi::{SpiOrigin, SpiWord};
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_si::{Count, Nanos};

    fn told(outcome: SpiOutcomeOwned, clocked: u8) -> Description {
        let mut words = SpiWord::of_bytes(Count::new(8), &[0x9F, 0], &[0xFF, 0xEF]).expect("whole");
        words[1].clocked = Count::new(clocked);
        let transfer = SpiTransferOwned {
            start: Nanos::new(0),
            end: Nanos::new(10),
            word: Count::new(8),
            origin: SpiOrigin::Lines,
            part: SpiPart::Whole,
            outcome,
            words: MaxLen::new(words).expect("few"),
        };
        TransferDescriber
            .describe(&transfer.to_ww_bytes_owned().expect("encodes"), 0, 3)
            .expect("a transfer")
    }

    #[test]
    fn a_transfer_is_told_with_what_is_wrong_with_it() {
        let whole = told(SpiOutcomeOwned::Done, 8);
        assert_eq!((whole.line.as_str(), whole.class), ("out 9F 00, in FF EF", TRANSFER_WHOLE));
        let short = told(SpiOutcomeOwned::Done, 3);
        assert_eq!((short.line.as_str(), short.class), ("out 9F 00(3 bits), in FF EF(3 bits)", TRANSFER_DOUBTFUL));
        assert_eq!(told(SpiOutcomeOwned::Lost, 8).class, TRANSFER_DOUBTFUL);
        assert!(TransferDescriber.describe(&[], 0, 3).is_none(), "no bytes are no transfer");
    }

    #[test]
    fn a_transfer_keeps_as_many_words_as_fit() {
        let words = SpiWord::of_bytes(Count::new(8), &[0x9F, 0, 0, 0], &[0xFF, 0xEF, 0x40, 0x18]).expect("whole");
        let transfer = SpiTransferOwned {
            start: Nanos::new(0),
            end: Nanos::new(10),
            word: Count::new(8),
            origin: SpiOrigin::Lines,
            part: SpiPart::Whole,
            outcome: SpiOutcomeOwned::Done,
            words: MaxLen::new(words).expect("few"),
        };
        let cut = TransferDescriber.shortened(&transfer.to_ww_bytes_owned().expect("encodes"));
        assert_eq!(cut[..2], ["out 9F 00 00…, in FF EF 40…", "out 9F 00…, in FF EF…"]);
        assert_eq!(cut.last().map(String::as_str), Some("out 9F…"), "a byte says more than a count of words");
        assert!(TransferDescriber.shortened(&[]).is_empty(), "no bytes are no transfer");
    }

    #[test]
    fn a_note_names_the_line_and_the_pulses() {
        let what = LineNoteWhatOwned::TakenOut {
            line: MaxLen::new("sck".to_owned()).unwrap(),
            pulses: Count::new(3),
            shortest: Nanos::new(12),
        };
        let note = LineNoteOwned { start: Nanos::new(0), end: Nanos::new(5), what };
        let told = NoteDescriber.describe(&note.to_ww_bytes_owned().unwrap(), 0, 3).unwrap();
        assert_eq!(told.line, "sck: 3 pulses shorter than 12 ns taken out");
    }

    #[test]
    fn a_note_says_that_the_filter_does_nothing() {
        let what = LineNoteWhatOwned::FilterIdle { shortest: Nanos::new(50), sample: Nanos::new(100) };
        let note = LineNoteOwned { start: Nanos::new(0), end: Nanos::new(5), what };
        let told = NoteDescriber.describe(&note.to_ww_bytes_owned().unwrap(), 0, 3).unwrap();
        assert_eq!(told.line, "sampled every 100 ns, so the filter of 50 ns takes nothing out");
    }

    #[test]
    fn a_note_says_how_many_words_were_not_read() {
        let what = LineNoteWhatOwned::NotRead {
            line: MaxLen::new("rx".to_owned()).unwrap(),
            words: Count::new(2),
        };
        let note = LineNoteOwned { start: Nanos::new(0), end: Nanos::new(5), what };
        let told = NoteDescriber.describe(&note.to_ww_bytes_owned().unwrap(), 0, 3).unwrap();
        assert_eq!((told.line.as_str(), told.class), ("rx: 2 words not read, as a level inside them is not known", 1));
    }
}
