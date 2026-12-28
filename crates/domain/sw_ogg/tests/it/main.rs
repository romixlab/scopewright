//! Ogg files read whole, damaged, cut and refused.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod asking;
mod corpus;
mod damaged;
mod fuzzed;

use std::io::Cursor;
use sw_ogg::{Codec, Damage, Head, OggError, OggFile};
use sw_sound_testkit::ogg;

/// What a file gave.
struct Read {
    head: Head,
    /// Where each block begins, and its samples of each channel.
    blocks: Vec<(u64, u64)>,
    /// Every value, silence in the holes.
    values: Vec<f32>,
    damage: Damage,
}

impl Read {
    /// The samples of each channel.
    fn samples(&self) -> u64 {
        self.blocks.last().map_or(0, |(first, len)| first + len)
    }

    /// The loudness of `channel`: its root mean square.
    fn loudness(&self, channel: usize) -> f64 {
        let channels = usize::from(self.head.channels.get());
        let of_channel: Vec<_> = self.values.iter().skip(channel).step_by(channels).map(|v| f64::from(*v)).collect();
        (of_channel.iter().map(|v| v * v).sum::<f64>() / of_channel.len() as f64).sqrt()
    }
}

fn open(bytes: &[u8]) -> OggFile<Cursor<&[u8]>> {
    OggFile::open(Cursor::new(bytes)).unwrap_or_else(|e| panic!("{e}"))
}

fn rest(file: &mut OggFile<Cursor<&[u8]>>) -> Read {
    let head = file.head().clone();
    let channels = usize::from(head.channels.get());
    let (mut blocks, mut values, mut block) = (Vec::new(), Vec::new(), Vec::new());
    while let Some(first) = file.next_block(&mut block).expect("memory reads") {
        let first = first.get();
        blocks.push((first, (block.len() / channels) as u64));
        values.resize(usize::try_from(first).expect("small") * channels, 0.0);
        values.extend_from_slice(&block);
    }
    Read { head, blocks, values, damage: file.damage() }
}

fn read(bytes: &[u8]) -> Read {
    rest(&mut open(bytes))
}

/// The error of a file that is refused.
fn refused(bytes: &[u8]) -> OggError {
    OggFile::open(Cursor::new(bytes)).expect_err("refused")
}

/// The loudness of a sine of `peak`.
fn sine(peak: f64) -> f64 {
    peak / 2f64.sqrt()
}

#[test]
fn an_opus_file_gives_its_samples_without_pre_skip_and_padding() {
    let file = read(ogg::MONO_OPUS);
    assert_eq!((file.head.codec, file.head.rate.get(), file.head.channels.get()), (Codec::Opus, 48_000, 1));
    assert_eq!(file.samples(), u64::from(ogg::OPUS_SAMPLES.get()));
    assert_eq!(file.head.samples.map(|n| n.get()), Some(file.samples()), "as its header counts them");
    assert!((file.loudness(0) - sine(0.5)).abs() < 0.02, "{}", file.loudness(0));
    assert_eq!(file.damage, Damage::default());
    let title = file.head.tags.iter().find(|(name, _)| name == "title");
    assert_eq!(title.map(|(_, value)| value.as_str()), Some("tone"));
}

#[test]
fn a_stereo_opus_file_keeps_its_sides() {
    let file = read(ogg::STEREO_OPUS);
    assert_eq!((file.head.channels.get(), file.samples()), (2, u64::from(ogg::OPUS_SAMPLES.get())));
    assert!((file.loudness(0) - sine(0.5)).abs() < 0.02, "left: {}", file.loudness(0));
    assert!((file.loudness(1) - sine(0.25)).abs() < 0.02, "right: {}", file.loudness(1));
}

#[test]
fn a_vorbis_file_gives_its_samples_up_to_its_end() {
    let file = read(ogg::MONO_VORBIS);
    assert_eq!((file.head.codec, file.head.rate.get(), file.head.channels.get()), (Codec::Vorbis, 44_100, 1));
    assert_eq!(file.samples(), u64::from(ogg::VORBIS_SAMPLES.get()));
    assert_eq!(file.head.samples.map(|n| n.get()), Some(file.samples()));
    assert!((file.loudness(0) - sine(0.5)).abs() < 0.02, "{}", file.loudness(0));
    assert_eq!(file.damage, Damage::default());
}

// the encoder joins these channels in several steps, one on top of the other
#[test]
fn a_vorbis_file_keeps_six_channels_apart() {
    let file = read(ogg::SIX_VORBIS);
    assert_eq!((file.head.codec, file.head.channels.get()), (Codec::Vorbis, 6));
    for (channel, full_scale) in ogg::SIX_LOUDNESS.into_iter().enumerate() {
        let loudness = file.loudness(channel);
        assert!((loudness - sine(full_scale)).abs() < 0.01, "channel {channel}: {loudness}");
    }
}

#[test]
fn a_file_of_many_pages_gives_a_block_for_each_without_a_hole() {
    for (bytes, samples, pages) in [
        (ogg::LONG_OPUS, ogg::LONG_OPUS_SAMPLES.get(), 16),
        (ogg::LONG_VORBIS, ogg::LONG_VORBIS_SAMPLES.get(), 14),
    ] {
        let file = read(bytes);
        assert_eq!(file.samples(), u64::from(samples));
        assert_eq!(file.head.samples.map(|n| n.get()), Some(u64::from(samples)));
        assert_eq!(file.blocks.len(), pages);
        assert_eq!(file.blocks.iter().map(|(_, len)| len).sum::<u64>(), u64::from(samples), "no hole");
        assert_eq!(file.damage, Damage::default());
    }
}

#[test]
fn a_rewound_file_gives_the_same_again() {
    for bytes in [ogg::LONG_OPUS, ogg::LONG_VORBIS] {
        let mut file = open(bytes);
        let once = rest(&mut file);
        file.rewind().expect("memory seeks");
        let again = rest(&mut file);
        assert_eq!(once.blocks, again.blocks);
        assert!(once.values == again.values, "other samples the second time");
    }
}

#[test]
fn the_output_gain_of_an_opus_file_is_applied() {
    let mut quiet = ogg::MONO_OPUS.to_vec();
    // the first packet begins after a page header of 28 bytes; its gain is at 16, here -6.0 dB
    quiet[28 + 16..28 + 18].copy_from_slice(&(-6 * 256i16).to_le_bytes());
    let file = read(&fuzzed::repaired(&quiet));
    let expected = sine(0.5) * 10f64.powf(-6.0 / 20.0);
    assert!((file.loudness(0) - expected).abs() < 0.01, "{}", file.loudness(0));
}

#[test]
fn what_is_no_opus_and_no_vorbis_is_refused_by_name() {
    let flac = refused(ogg::FLAC);
    assert!(matches!(flac, OggError::Codec("FLAC")), "{flac:?}");
    assert_eq!(flac.to_string(), "the Ogg file holds FLAC; only Opus and Vorbis open");
    assert!(matches!(refused(b""), OggError::NotOgg));
    assert!(matches!(refused(&[b'O'; 100_000]), OggError::NotOgg));
}
