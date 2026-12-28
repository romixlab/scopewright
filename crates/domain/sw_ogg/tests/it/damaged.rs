//! Files with damaged, missing and foreign pages.

use crate::{fuzzed, open, read, refused};
use sw_ogg::OggError;
use sw_sound_testkit::ogg;

/// Samples of a page of [ogg::LONG_OPUS].
const PAGE: u64 = 9_600;
/// Its pages before those of sound.
const HEADERS: usize = 2;

/// `file` without its page `gone`.
fn without(file: &[u8], gone: usize) -> Vec<u8> {
    let mut starts = ogg::pages(file);
    starts.push(file.len());
    [&file[..starts[gone]], &file[starts[gone + 1]..]].concat()
}

#[test]
fn a_missing_page_leaves_silence_of_its_length() {
    let file = read(&without(ogg::LONG_OPUS, HEADERS + 5));
    assert_eq!(file.samples(), u64::from(ogg::LONG_OPUS_SAMPLES.get()), "what follows keeps its time");
    let (before, after) = (file.blocks[4], file.blocks[5]);
    assert_eq!(after.0 - (before.0 + before.1), PAGE);
    assert_eq!((file.damage.losses.get(), file.damage.is_cut), (1, false));
    assert!(file.damage.has_holes());
}

#[test]
fn a_damaged_page_is_left_out() {
    for (bytes, samples) in [
        (ogg::LONG_OPUS, ogg::LONG_OPUS_SAMPLES.get()),
        (ogg::LONG_VORBIS, ogg::LONG_VORBIS_SAMPLES.get()),
    ] {
        let mut damaged = bytes.to_vec();
        let starts = ogg::pages(bytes);
        damaged[starts[6] + 100] ^= 0x10;
        let file = read(&damaged);
        assert_eq!(file.samples(), u64::from(samples), "what follows keeps its time");
        assert_eq!(file.damage.skipped.get(), (starts[7] - starts[6]) as u64);
        assert_eq!(file.damage.losses.get(), 1);
        assert!(file.blocks.iter().map(|(_, len)| len).sum::<u64>() < u64::from(samples), "a hole");
    }
}

#[test]
fn bytes_between_pages_lose_nothing() {
    let at = ogg::pages(ogg::LONG_OPUS)[6];
    let file = read(&[&ogg::LONG_OPUS[..at], b"OggS and what is no page", &ogg::LONG_OPUS[at..]].concat());
    assert_eq!(file.blocks.iter().map(|(_, len)| len).sum::<u64>(), u64::from(ogg::LONG_OPUS_SAMPLES.get()));
    assert_eq!((file.damage.skipped.get(), file.damage.losses.get()), (24, 0));
}

#[test]
fn a_cut_file_gives_its_good_part() {
    let last = *ogg::pages(ogg::LONG_OPUS).last().expect("pages");
    // the last page is cut in its middle
    let file = read(&ogg::LONG_OPUS[..last + 40]);
    // the pages before say 15 times 9600, 312 of them the pre-skip
    assert_eq!(file.samples(), 15 * PAGE - 312);
    assert_eq!(
        file.head.samples.map(|n| n.get()),
        Some(file.samples()),
        "its length is that of its last whole page"
    );
    assert!(file.damage.is_cut);
    assert!(!file.damage.has_holes(), "what is there is whole");

    let last = *ogg::pages(ogg::LONG_VORBIS).last().expect("pages");
    let file = read(&ogg::LONG_VORBIS[..last]);
    assert_eq!((file.samples(), file.damage.is_cut, file.damage.has_holes()), (23_040, true, false));
}

#[test]
fn a_file_cut_anywhere_gives_a_part_or_an_error() {
    for (bytes, samples) in [
        (ogg::MONO_OPUS, ogg::OPUS_SAMPLES.get()),
        (ogg::MONO_VORBIS, ogg::VORBIS_SAMPLES.get()),
    ] {
        for len in 0..bytes.len() {
            let read = fuzzed::check(&bytes[..len]);
            assert!(read.is_none_or(|read| read <= u64::from(samples)), "{len} bytes give {read:?} samples");
        }
    }
}

#[test]
fn a_header_without_sound_is_refused() {
    let sound = ogg::pages(ogg::MONO_OPUS)[HEADERS];
    assert!(matches!(refused(&ogg::MONO_OPUS[..sound]), OggError::Empty));
    let second = ogg::pages(ogg::MONO_VORBIS)[1];
    assert!(matches!(refused(&ogg::MONO_VORBIS[..second]), OggError::Header(_)), "no setup");
    assert!(
        matches!(refused(&ogg::MONO_OPUS[second..]), OggError::Header(_) | OggError::NotOgg),
        "no first page"
    );
}

#[test]
fn an_opus_file_without_its_tags_still_reads() {
    let file = read(&without(ogg::LONG_OPUS, 1));
    assert_eq!((file.samples(), file.head.tags.len()), (u64::from(ogg::LONG_OPUS_SAMPLES.get()), 0));
    assert!(file.damage.has_holes(), "the loss is told");
}

#[test]
fn of_two_sounds_in_a_row_the_first_is_read() {
    let file = read(&[ogg::MONO_OPUS, ogg::MONO_VORBIS].concat());
    assert_eq!(file.samples(), u64::from(ogg::OPUS_SAMPLES.get()));
    assert!(file.damage.has_more);
    assert!(!file.damage.has_holes());
}

#[test]
fn a_changed_byte_never_panics() {
    for bytes in [ogg::MONO_OPUS, ogg::MONO_VORBIS] {
        for at in (0..bytes.len()).step_by(7) {
            let mut changed = bytes.to_vec();
            changed[at] ^= 0x55;
            fuzzed::check(&changed);
        }
    }
}

#[test]
fn a_position_far_away_does_not_fill_the_disk() {
    let mut far = ogg::LONG_OPUS.to_vec();
    let page = ogg::pages(ogg::LONG_OPUS)[8];
    // a position of about 2^54
    far[page + 6 + 6] = 0x40;
    let far = fuzzed::repaired(&far);
    let mut file = open(&far);
    let mut block = Vec::new();
    let mut last = 0;
    while let Some(first) = file.next_block(&mut block).expect("memory reads") {
        last = first.get();
    }
    assert!(last < 5_000_000, "at most 2^22 samples of silence: {last}");
}
