//! The line that sends: bytes typed in hex, and what came back beside them.

use crate::calls::Answer;
use crate::named::name;
use egui::{Button, Role, TextEdit, Ui};
use sw_api::sw_items::spi::{SPI_WORD_BITS_MAX, SpiBits, SpiWord};
use ve_theme::{Tip, Tone, UiExt as _, props};
use ww_si::units::Bit;
use ww_si::{Bytes, Count};

/// Width of the field of the bytes, in points.
const FIELD_WIDTH: f32 = 320.0;
/// The words of a bus whose configuration is not known: bytes.
pub(crate) const BYTE: Count<Bit, u8> = Count::new(8);

/// What is typed, and the last answer.
#[derive(Default)]
pub(crate) struct Line {
    typed: String,
    /// What came back last, and the size of the words it was sent as.
    answer: Option<(Answer, Count<Bit, u8>)>,
}

impl Line {
    /// Keeps what came back of words of `word` bits.
    pub(crate) fn answered(&mut self, answer: Answer, word: Count<Bit, u8>) {
        self.answer = Some((answer, word));
    }

    /// Draws the line; the bytes to send when the person said so. `off` says why nothing can be sent now, `len_max` is the most
    /// the bus takes at once.
    pub(crate) fn ui(&mut self, ui: &mut Ui, off: Option<&str>, (word, len_max): (Count<Bit, u8>, Bytes<u16>)) -> Option<Vec<u8>> {
        let mut asked = None;
        ui.horizontal_wrapped(|ui| {
            let field = ui.add(TextEdit::singleline(&mut self.typed).desired_width(FIELD_WIDTH).hint_text("hex: 9F 00 00"));
            name(&field, Role::TextInput, "Bytes to send");
            let about = format!(
                "Words of {} bits in hex, with or without a space between two; at most {} bytes. The chip answers while they go out: send a \
                 00 for each byte to read",
                word.get(),
                len_max.get()
            );
            Tip::new("Bytes to send").text(about).show(field);
            let bytes = parse(&self.typed, word, len_max);
            let why = off.or(bytes.as_ref().err().map(String::as_str));
            let send = ui.add_enabled(why.is_none(), Button::new("Send"));
            let about = "Sends the bytes in one transfer, chip select held for all of them if the bus is set up so";
            if Tip::new("Send").text(about).off_because(why).show(send).clicked() {
                asked = bytes.ok();
            }
            self.came_back(ui);
        });
        self.refused(ui);
        asked
    }

    /// The answer, beside the button.
    fn came_back(&self, ui: &mut Ui) {
        let Some((Answer { out, back: Ok(back) }, word)) = &self.answer else {
            return;
        };
        let shown = ui.monospace(format!("sent {}, came back {}", text(out, *word), text(back, *word)));
        Tip::new("Answer")
            .text("The last bytes sent from here, and what the chip sent meanwhile")
            .show(shown);
        if back.len() != out.len() {
            ui.muted_label("The bus answered another number of bytes than it was sent");
        }
    }

    /// Why the last transfer was not made, below the line.
    fn refused(&self, ui: &mut Ui) {
        if let Some((Answer { back: Err(why), .. }, _)) = &self.answer {
            props::notice(ui, Tone::Crit, format!("Not sent: {why}"));
        }
    }
}

/// `bytes` of the bus as words of `word` bits in hex; the plain bytes when they make no whole words.
fn text(bytes: &[u8], word: Count<Bit, u8>) -> String {
    let words = |word| {
        let words = SpiWord::of_bytes(word, bytes, &[]).ok()?;
        let texts: Vec<String> = words.iter().filter_map(|of| of.mosi).map(|bits: SpiBits| bits.text(word)).collect();
        Some(texts.join(" "))
    };
    let text = words(word).or_else(|| words(BYTE)).unwrap_or_default();
    if text.is_empty() { "nothing".to_owned() } else { text }
}

/// The bytes the bus takes for a word of `word` bits.
fn stride_of(word: Count<Bit, u8>) -> Result<usize, String> {
    match word.get() {
        1..=8 => Ok(1),
        9..=16 => Ok(2),
        17..=32 => Ok(4),
        bits => Err(format!("a word has 1 to {} bits, not {bits}", SPI_WORD_BITS_MAX.get())),
    }
}

/// The hex digits of `run`: a short one is one word, a long one is words of `width` digits without a space between them.
fn digits_of(run: &str, width: usize) -> Result<&str, String> {
    let digits = run.strip_prefix("0x").or_else(|| run.strip_prefix("0X")).unwrap_or(run);
    if digits.is_empty() || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return Err(format!("{run} is no hex number"));
    }
    if digits.len() > width && digits.len() % width != 0 {
        return Err(format!("{run} makes no whole words of {width} digits"));
    }
    Ok(digits)
}

/// The word that the hex `digits` name, which has at most `word` bits.
fn value_of(digits: &str, word: Count<Bit, u8>) -> Result<u32, String> {
    let value = u32::from_str_radix(digits, 16).map_err(|error| format!("{digits}: {error}"))?;
    if u32::BITS - value.leading_zeros() > u32::from(word.get()) {
        return Err(format!("{digits} has more than {} bits", word.get()));
    }
    Ok(value)
}

/// The bytes `typed` names as words of `word` bits in hex, each little-endian as the bus takes it, at most `len_max`; or what is
/// wrong with them.
fn parse(typed: &str, word: Count<Bit, u8>, len_max: Bytes<u16>) -> Result<Vec<u8>, String> {
    let stride = stride_of(word)?;
    // two digits a byte
    let width = stride * 2;
    let mut bytes = Vec::new();
    for run in typed.split([' ', '\t', ',', ':']).filter(|run| !run.is_empty()) {
        let digits = digits_of(run, width)?;
        for at in (0..digits.len()).step_by(width) {
            let digits = digits.get(at..digits.len().min(at + width)).unwrap_or_default();
            bytes.extend(value_of(digits, word)?.to_le_bytes().into_iter().take(stride));
            if bytes.len() > usize::from(len_max.get()) {
                return Err(format!("the bus takes at most {} bytes in one transfer", len_max.get()));
            }
        }
    }
    if bytes.is_empty() {
        return Err("no bytes are typed".to_owned());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAX: Bytes<u16> = Bytes::new(4);

    #[test]
    fn bytes_are_typed_with_and_without_spaces() {
        assert_eq!(parse("9f 00,0xEF", BYTE, MAX), Ok(vec![0x9F, 0, 0xEF]));
        assert_eq!(parse("9F0a", BYTE, MAX), Ok(vec![0x9F, 0x0A]));
        assert_eq!(parse(" 7 ", BYTE, MAX), Ok(vec![7]));
    }

    #[test]
    fn what_is_wrong_is_said() {
        assert_eq!(parse(" ", BYTE, MAX), Err("no bytes are typed".to_owned()));
        assert_eq!(parse("9F0", BYTE, MAX), Err("9F0 makes no whole words of 2 digits".to_owned()));
        assert_eq!(parse("xy", BYTE, MAX), Err("xy is no hex number".to_owned()));
        assert_eq!(parse("+1", BYTE, MAX), Err("+1 is no hex number".to_owned()));
        assert_eq!(parse("0x", BYTE, MAX), Err("0x is no hex number".to_owned()));
        assert_eq!(parse("\u{e9}1", BYTE, MAX), Err("\u{e9}1 is no hex number".to_owned()));
        assert_eq!(parse("0102030405", BYTE, MAX), Err("the bus takes at most 4 bytes in one transfer".to_owned()));
        assert_eq!(parse("80", Count::new(7), MAX), Err("80 has more than 7 bits".to_owned()));
        assert_eq!(parse("1", Count::new(33), MAX), Err("a word has 1 to 32 bits, not 33".to_owned()));
    }

    #[test]
    fn a_long_word_goes_out_little_endian_and_reads_back_as_typed() {
        let word = Count::new(12);
        let bytes = parse("ABC 1", word, MAX).expect("two words");
        assert_eq!(bytes, [0xBC, 0x0A, 1, 0]);
        assert_eq!(text(&bytes, word), "ABC 001");
        assert_eq!(text(&[0xBC], word), "BC", "half a word is told as its byte");
        assert_eq!(text(&[], word), "nothing");
    }
}
