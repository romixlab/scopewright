//! Tones in Ogg files: a sine of 1 kHz at half of full scale, made by ffmpeg with libopus and libvorbis. In
//! [STEREO_OPUS] the right channel is 500 Hz at a quarter.

use exact_units::Count;
use exact_units::units::Sample;

/// Opus, one channel: 0.25 s, on one page of sound that is the last. Its tag `title` is `tone`.
pub const MONO_OPUS: &[u8] = include_bytes!("../clips/mono.opus");
/// Opus, two channels: 0.25 s.
pub const STEREO_OPUS: &[u8] = include_bytes!("../clips/stereo.opus");
/// Opus, one channel: 3 s on 16 pages of 0.2 s.
pub const LONG_OPUS: &[u8] = include_bytes!("../clips/long.opus");
/// Vorbis at 44.1 kHz, one channel: 0.25 s, on one page of sound that is the last.
pub const MONO_VORBIS: &[u8] = include_bytes!("../clips/mono.ogg");
/// Vorbis at 8 kHz, one channel: 3 s on 14 pages.
pub const LONG_VORBIS: &[u8] = include_bytes!("../clips/long.ogg");
/// Vorbis at 48 kHz, six channels: 0.25 s. Each has a tone of its own, as loud as [SIX_LOUDNESS] says.
pub const SIX_VORBIS: &[u8] = include_bytes!("../clips/six.ogg");
/// Full scale of the tone of each channel of [SIX_VORBIS], in the order of a WAV file.
pub const SIX_LOUDNESS: [f64; 6] = [0.5, 0.4, 0.3, 0.1, 0.25, 0.2];
/// FLAC in an Ogg file, which is not read.
pub const FLAC: &[u8] = include_bytes!("../clips/flac.oga");

/// Samples of [MONO_OPUS] and of each channel of [STEREO_OPUS], at 48 kHz.
pub const OPUS_SAMPLES: Count<Sample, u32> = Count::new(12_000);
/// Samples of [LONG_OPUS], at 48 kHz.
pub const LONG_OPUS_SAMPLES: Count<Sample, u32> = Count::new(144_000);
/// Samples of [MONO_VORBIS], at 44.1 kHz.
pub const VORBIS_SAMPLES: Count<Sample, u32> = Count::new(11_025);
/// Samples of [LONG_VORBIS], at 8 kHz.
pub const LONG_VORBIS_SAMPLES: Count<Sample, u32> = Count::new(24_000);

/// Where each page of `file`, an undamaged Ogg file, begins.
///
/// # Panics
///
/// `file` is no whole Ogg file.
pub fn pages(file: &[u8]) -> Vec<usize> {
    let mut starts = Vec::new();
    let mut at = 0;
    while at < file.len() {
        let page = file.get(at..).expect("within the file");
        assert!(page.starts_with(b"OggS"), "no page at {at}");
        starts.push(at);
        let count = usize::from(*page.get(26).expect("a page's header"));
        let laces = page.get(27..27 + count).expect("a page's segment lengths");
        at += 27 + count + laces.iter().map(|lace| usize::from(*lace)).sum::<usize>();
    }
    starts
}
