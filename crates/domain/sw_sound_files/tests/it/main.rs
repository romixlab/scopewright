//! Sound files of every format read whole, damaged, cut and refused.

#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

mod asking;
mod corpus;
mod damaged;
mod fuzzed;
mod made;
mod same;

use exact_units::Index;
use std::io::Cursor;
use sw_sound_files::{Damage, Ends, Head, SampleValue, SoundFile, SoundFileError};
use sw_sound_testkit::files::{self, ALL, COMMON, File};

/// A file of each format that says how long it is.
fn every() -> impl Iterator<Item = File> {
    COMMON.into_iter().chain(ALL)
}

/// What a file gave.
struct Read<T> {
    head: Head,
    /// Every value, silence in the holes.
    values: Vec<T>,
    damage: Damage,
}

impl<T: SampleValue + Copy + Default + Into<f64>> Read<T> {
    /// The samples of each channel.
    fn samples(&self) -> usize {
        self.values.len() / usize::from(self.head.shape.channels.get())
    }

    /// The values of `channel`.
    fn channel(&self, channel: usize) -> Vec<f64> {
        let channels = usize::from(self.head.shape.channels.get());
        self.values.iter().skip(channel).step_by(channels).map(|value| (*value).into()).collect()
    }
}

/// The root mean square of `values`.
fn loudness(values: &[f64]) -> f64 {
    (values.iter().map(|value| value * value).sum::<f64>() / values.len() as f64).sqrt()
}

/// Where the loudest of `values` is.
fn loudest(values: &[f64]) -> usize {
    let of = |at: &usize| values[*at].abs();
    (0..values.len()).max_by(|a, b| of(a).total_cmp(&of(b))).expect("values")
}

fn open(bytes: &[u8], extension: Option<&str>) -> SoundFile {
    SoundFile::open(Box::new(Cursor::new(bytes.to_vec())), extension).unwrap_or_else(|e| panic!("{e}"))
}

fn rest<T: SampleValue + Default + Copy>(file: &mut SoundFile) -> Read<T> {
    let head = file.head().clone();
    let channels = usize::from(head.shape.channels.get());
    let (mut values, mut block) = (Vec::new(), Vec::new());
    while let Some(first) = file.next_block(&mut block).expect("memory reads") {
        let first = usize::try_from(first.get()).expect("small") * channels;
        assert!(first >= values.len(), "a block goes back");
        values.resize(first, T::default());
        values.extend_from_slice(&block);
    }
    Read { head, values, damage: file.damage() }
}

fn read(bytes: &[u8]) -> Read<f32> {
    rest(&mut open(bytes, None))
}

/// The error of a file that is refused.
fn refused(bytes: &[u8]) -> SoundFileError {
    SoundFile::open(Box::new(Cursor::new(bytes.to_vec())), None).expect_err("refused")
}

/// Whether `file` gives the sound it was made of: its click in its place and its sine as loud as it was.
fn assert_sounds(file: File, read: &Read<f32>) {
    let name = file.name;
    let (click, tone) = (file.click.get() as usize, file.tone.get() as usize);
    let peaks = match (file.channels, file.container) {
        (2, _) => vec![0.5, 0.25],
        // its source has one channel
        (_, "mp3") => vec![0.5],
        // both channels mixed: integers to their mean, floats to their sum by the square root of 2
        (_, _) if file.is_exact => vec![0.375],
        _ => vec![0.75 / 2f64.sqrt()],
    };
    for (channel, peak) in peaks.into_iter().enumerate() {
        let values = read.channel(channel);
        let before_tone = &values[..tone - 100];
        assert_eq!(loudest(before_tone), click, "{name}: the click of channel {channel}");
        // away from its ends, where a lossy codec smears
        let loud = loudness(&values[tone + 200..values.len() - 100]);
        assert!((loud - peak / 2f64.sqrt()).abs() < 0.02, "{name}: the sine of channel {channel} at {loud}");
        if file.is_exact {
            assert!((values[click] - 0.9).abs() < 1e-4, "{name}: a click at {}", values[click]);
            assert!(values[..click].iter().all(|value| *value == 0.0), "{name}: silence before the click");
        }
    }
}

#[test]
fn every_format_gives_the_sound_it_was_made_of() {
    for file in every() {
        let name = file.name;
        let read = read(file.bytes);
        let shape = read.head.shape;
        assert_eq!((read.head.container, read.head.codec), (file.container, file.codec), "{name}");
        assert_eq!((shape.rate.get(), shape.channels.get()), (file.rate.get(), u16::from(file.channels)), "{name}");
        assert_eq!(read.samples(), file.samples.get() as usize, "{name}");
        assert_eq!(
            read.head.samples.map(|n| n.get()),
            Some(u64::from(file.samples.get())),
            "{name}: as its header counts them"
        );
        let own = Damage {
            has_more: name == "film.mp4",
            has_picture: name == "film.mp4",
            ..Damage::default()
        };
        assert_eq!(read.damage, own, "{name}");
        let adds_silence = matches!(file.codec, "mp3" | "aac");
        assert_eq!(read.head.ends, if adds_silence { Ends::Cut } else { Ends::Whole }, "{name}");
        assert_sounds(file, &read);
    }
}

#[test]
fn a_file_keeps_its_scale_in_every_type() {
    for file in every() {
        let floats = read(file.bytes);
        let short: Read<i16> = rest(&mut open(file.bytes, None));
        let long: Read<i32> = rest(&mut open(file.bytes, None));
        assert_eq!((short.values.len(), long.values.len()), (floats.values.len(), floats.values.len()), "{}", file.name);
        for (n, value) in floats.values.iter().enumerate() {
            let (short, long) = (f64::from(short.values[n]) / 32_768.0, f64::from(long.values[n]) / 2_147_483_648.0);
            assert!((short - f64::from(*value)).abs() < 5e-5, "{} at {n}: {short} for {value}", file.name);
            assert!((long - f64::from(*value)).abs() < 1e-6, "{} at {n}: {long} for {value}", file.name);
        }
    }
}

#[test]
fn a_rewound_file_gives_the_same_again() {
    for file in every().chain([files::PLAIN_MP3]) {
        let mut sound = open(file.bytes, None);
        let once: Read<f32> = rest(&mut sound);
        sound.rewind().expect("memory seeks");
        let again: Read<f32> = rest(&mut sound);
        assert!(once.values == again.values, "{}: other samples the second time", file.name);
        assert_eq!(once.damage, again.damage, "{}", file.name);
    }
}

#[test]
fn a_sought_file_goes_on_from_there() {
    for file in every() {
        let whole = read(file.bytes);
        let mut sound = open(file.bytes, None);
        let to = u64::from(file.tone.get()) + 123;
        if !sound.seek(Index::new(to)) {
            assert!(matches!(file.container, "mp3" | "flac"), "{} does not seek", file.name);
            continue;
        }
        let mut block = Vec::<f32>::new();
        let mut first = sound.next_block(&mut block).expect("memory reads").expect("a block");
        while block.is_empty() {
            first = sound.next_block(&mut block).expect("memory reads").expect("a block");
        }
        assert_eq!(first.get(), to, "{}", file.name);
        let from = to as usize * usize::from(file.channels);
        for (n, value) in block.iter().enumerate() {
            assert!((value - whole.values[from + n]).abs() < 1e-3, "{} at {n} after the seek", file.name);
        }
        assert!(!sound.seek(Index::new(u64::from(file.samples.get()) + 1)), "{}: past the end", file.name);
    }
}

#[test]
fn the_title_of_a_file_is_read() {
    for file in [
        files::TONE_WAV,
        files::TONE_FLAC,
        files::LAME_MP3,
        files::AAC_M4A,
        files::ALAC_M4A,
        files::TONE_RF64,
    ] {
        let head = open(file.bytes, None).head().clone();
        let title = head.tags.iter().find(|(name, _)| name == "title");
        assert_eq!(title.map(|(_, value)| value.as_str()), Some("tone"), "{}", file.name);
    }
}

#[test]
fn a_film_says_what_is_left_out() {
    let film = open(files::FILM_MP4.bytes, Some("mp4"));
    assert_eq!(film.missing().as_deref(), Some("it holds more sounds and its picture is left out"));
}

#[test]
fn an_mp3_file_that_does_not_say_its_length_says_so() {
    let mut file = open(files::PLAIN_MP3.bytes, None);
    assert_eq!((file.head().samples, file.head().ends), (None, Ends::Unknown));
    let about = file.samples_about().map(|n| n.get()).expect("an estimate");
    assert!((11_025..16_000).contains(&about), "about {about} samples");
    assert_eq!(file.missing().as_deref(), Some("an encoder's silence may surround it"));
    let read: Read<f32> = rest(&mut file);
    assert_eq!(read.damage, Damage::default());
    let samples = files::PLAIN_MP3.samples.get() as usize;
    assert!(read.samples() > samples && read.samples().is_multiple_of(1152), "{} samples", read.samples());
    // the click is late by the delay of the encoder and of the decoder, which stay in
    assert_eq!(loudest(&read.channel(0)[..5000]), files::PLAIN_MP3.click.get() as usize + 1105);
}

#[test]
fn a_codec_that_is_not_read_is_named() {
    assert_eq!(refused(files::AC3_MP4).to_string(), "the MP4 file holds AC-3, which is not read");
    assert_eq!(
        refused(files::FRAGMENTS_MP4).to_string(),
        "the MP4 file holds its sound in fragments, which is not read"
    );
    assert!(matches!(refused(b"nothing of the kind"), SoundFileError::Unknown));
    assert!(matches!(refused(b""), SoundFileError::Unknown));
}
