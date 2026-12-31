//! A frame of a monitor as a transfer.

use crate::place::Placed;
use sw_items::spi::{SPI_ERROR_MAX, SpiOrigin, SpiOutcomeOwned, SpiPart, SpiTransferOwned, SpiWord};
use ww_api::prelude::MaxLen;
use ww_si::units::Bit;
use ww_si::{Count, Nanos};
use ww_spi::SpiFrameOwned;

/// The transfer `frame` tells, read in words of `word` bits, from 1 to 32, at its place on the session's clock.
///
/// Its two sides are as long as each other, or one was not watched and is empty. Sides that differ are a fault the
/// transfer names, with what each of them holds.
pub(crate) fn transfer(frame: &SpiFrameOwned, word: Count<Bit, u8>, at: Placed) -> SpiTransferOwned {
    let words = words(word, &frame.mosi, &frame.miso);
    SpiTransferOwned {
        start: Nanos::new(at.start.0),
        end: Nanos::new(at.end.0),
        word,
        origin: SpiOrigin::Monitor,
        part: SpiPart::Whole,
        outcome: outcome(frame, word),
        words: MaxLen::new(words).expect("no more words than a frame has bytes"),
    }
}

/// How the transfer of `frame` ended.
fn outcome(frame: &SpiFrameOwned, word: Count<Bit, u8>) -> SpiOutcomeOwned {
    let (out, back) = (frame.mosi.len(), frame.miso.len());
    if out != back && out != 0 && back != 0 {
        return failed(&format!("MOSI and MISO differ in length: {out} and {back} bytes"));
    }
    if frame.truncated {
        return SpiOutcomeOwned::Cut;
    }
    if out.max(back) % word_bytes(word) != 0 {
        return failed("the last word lacks bytes");
    }
    SpiOutcomeOwned::Done
}

fn failed(why: &str) -> SpiOutcomeOwned {
    let error = MaxLen::<_, SPI_ERROR_MAX>::new(why.to_owned()).expect("a short text of this module");
    SpiOutcomeOwned::Failed { error }
}

/// The whole words of each side, one beside the other; the longer side goes on alone.
fn words(word: Count<Bit, u8>, mosi: &[u8], miso: &[u8]) -> Vec<SpiWord> {
    let whole = |side: &[u8]| side.split_at(side.len() - side.len() % word_bytes(word)).0.to_vec();
    let side = |mosi: &[u8], miso: &[u8]| SpiWord::of_bytes(word, mosi, miso).expect("whole words of a size that was checked");
    let out = side(&whole(mosi), &[]);
    let back = side(&[], &whole(miso));
    let (mut longer, shorter, is_out) = if out.len() >= back.len() {
        (out, back, true)
    } else {
        (back, out, false)
    };
    for (word, other) in longer.iter_mut().zip(shorter) {
        if is_out {
            word.miso = other.miso;
        } else {
            word.mosi = other.mosi;
        }
    }
    longer
}

/// The bytes a word of `word` bits travels as in `ww_spi`: 1, 2 or 4.
fn word_bytes(word: Count<Bit, u8>) -> usize {
    usize::from(word.get().div_ceil(8).next_power_of_two())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_capture::Tick;
    use ww_si::Second;

    const BYTE: Count<Bit, u8> = Count::new(8);

    fn frame(mosi: &[u8], miso: &[u8], truncated: bool) -> SpiFrameOwned {
        SpiFrameOwned {
            end: Second::micro(9_u32),
            truncated,
            mosi: MaxLen::new(mosi.to_vec()).expect("short"),
            miso: MaxLen::new(miso.to_vec()).expect("short"),
        }
    }

    fn line(word: u8, frame: &SpiFrameOwned) -> String {
        transfer(frame, Count::new(word), Placed { start: Tick(5), end: Tick(9) }).line()
    }

    #[test]
    fn a_frame_is_a_transfer_of_a_monitor_without_the_times_of_its_words() {
        let told = transfer(&frame(&[0x9F, 0], &[0xFF, 0xEF], false), BYTE, Placed { start: Tick(5), end: Tick(9) });
        assert_eq!((told.start, told.end), (Nanos::new(5), Nanos::new(9)));
        assert_eq!((told.origin, told.part), (SpiOrigin::Monitor, SpiPart::Whole));
        assert!(told.words.iter().all(|word| word.time.is_none()), "a monitor tells no time of a word");
        assert_eq!(told.line(), "out 9F 00, in FF EF");
    }

    #[test]
    fn a_side_that_was_not_watched_is_no_fault() {
        assert_eq!(line(8, &frame(&[1, 2], &[], false)), "out 01 02");
        assert_eq!(line(8, &frame(&[], &[3], false)), "in 03");
        assert_eq!(line(8, &frame(&[], &[], false)), "no words", "chip select without a clock");
    }

    #[test]
    fn sides_of_different_length_are_named_and_both_kept() {
        let more_out = line(8, &frame(&[1, 2, 3], &[4, 5], false));
        assert_eq!(more_out, "out 01 02 03, in 04 05: failed: MOSI and MISO differ in length: 3 and 2 bytes");
        let more_in = line(8, &frame(&[1], &[4, 5], true));
        assert_eq!(more_in, "out 01, in 04 05: failed: MOSI and MISO differ in length: 1 and 2 bytes");
    }

    #[test]
    fn a_frame_the_device_cut_is_cut() {
        assert_eq!(line(8, &frame(&[1], &[2], true)), "out 01, in 02: cut by the device");
        assert_eq!(line(16, &frame(&[1, 0, 2], &[], true)), "out 0001: cut by the device", "its last word is not whole");
    }

    #[test]
    fn long_words_are_little_endian_and_whole() {
        assert_eq!(line(16, &frame(&[0x34, 0x12], &[0xCD, 0xAB], false)), "out 1234, in ABCD");
        assert_eq!(line(24, &frame(&[0x56, 0x34, 0x12, 0], &[], false)), "out 123456");
        assert_eq!(line(16, &frame(&[1, 0, 2], &[], false)), "out 0001: failed: the last word lacks bytes");
    }
}
