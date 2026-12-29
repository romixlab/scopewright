//! What a sound file says of itself, kept with the run it was read onto (FILE-6): its rate, channels, sample format and
//! length, its container and codec, and its tags, as the application item of the run's record; and the text a sound
//! track's lane shows of it.

use crate::{Encoding, SoundFile};
use eventfull_core::{RunRecordOwned, TypedItemOwned};
use sw_items::ITEMS_CRATE;
use sw_items::sound::{
    FORMAT_NAME_MAX, SOUND_SOURCE_PATH, SampleFormat, SoundSourceOwned, SoundTagOwned, TAG_NAME_MAX, TAG_VALUE_MAX, TAGS_MAX,
};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};
use ww_si::exact_units::format::{Digits, Format};
use ww_si::exact_units::units::{Hertz, Second};
use ww_si::exact_units::{Fraction, Prefix, Unit as _};
use ww_si::units::{Bit, Channel, Sample};
use ww_si::{Count, Hz};

/// Digits after the point of a length in seconds: to the millisecond.
const LENGTH_DECIMALS: u8 = 3;

/// What `file` says of itself.
pub fn source(file: &SoundFile) -> SoundSourceOwned {
    let head = file.head();
    let tags = head.tags.iter().take(TAGS_MAX).map(|(name, value)| SoundTagOwned {
        name: cut::<TAG_NAME_MAX>(name),
        value: cut::<TAG_VALUE_MAX>(value),
    });
    SoundSourceOwned {
        rate: Hz::new(head.shape.rate.get()),
        channels: Count::<Channel, u16>::new(head.shape.channels.get()),
        format: format_of(head.encoding),
        bits: head.bits.and_then(|b| u8::try_from(b.get()).ok()).map(Count::<Bit, u8>::new),
        samples: head.samples,
        container: cut::<FORMAT_NAME_MAX>(head.container),
        codec: cut::<FORMAT_NAME_MAX>(head.codec),
        tags: MaxLen::new(tags.collect::<Vec<_>>().into()).expect("at most TAGS_MAX tags taken"),
    }
}

/// `source` as the application item of the record of the run its file is read onto.
///
/// # Errors
///
/// The error of encoding it.
pub fn source_item(source: &SoundSourceOwned) -> Result<TypedItemOwned, ww_api::shrink_wrap::Error> {
    let ty = sw_items::type_ref_owned(SOUND_SOURCE_PATH);
    Ok(TypedItemOwned { ty, value: source.to_ww_bytes_owned()? })
}

/// What the file read onto the run of `record` said of itself; none for a run no sound file was read onto, or whose
/// item does not decode.
pub fn source_of(record: &RunRecordOwned) -> Option<SoundSourceOwned> {
    source_of_item(record.application.as_ref()?)
}

/// What the file said of itself in `item`; none for an item of another type or one that does not decode.
pub fn source_of_item(item: &TypedItemOwned) -> Option<SoundSourceOwned> {
    if item.ty.krate.crate_id != ITEMS_CRATE || item.ty.path != SOUND_SOURCE_PATH {
        return None;
    }
    SoundSourceOwned::from_ww_bytes_owned(&item.value).ok()
}

/// The text a sound track's lane shows of what its file said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceText {
    /// One line: `sound · WAV · 48 kHz · 24-bit · 2 channels`.
    pub line: String,
    /// The file's rows, name and value: container, codec, sample format, rate, channels, length.
    pub file: Vec<(String, String)>,
    /// Its tags, name and value, in the file's order.
    pub tags: Vec<(String, String)>,
}

/// The rate, sample format and channels of `source`, for its lane's head: `48 kHz · 24-bit · 2 channels`.
pub fn facts_text(source: &SoundSourceOwned) -> String {
    let channels = source.channels.get();
    let channels = if channels == 1 {
        "1 channel".to_owned()
    } else {
        format!("{channels} channels")
    };
    format!("{} · {} · {channels}", rate_text(source.rate), depth(source))
}

/// The text a sound track's lane shows of `source`.
pub fn source_text(source: &SoundSourceOwned) -> SourceText {
    let container = container_name(source.container.as_str());
    let line = format!("sound · {container} · {}", facts_text(source));
    let mut file = vec![
        ("container".to_owned(), container),
        ("codec".to_owned(), source.codec.as_str().to_owned()),
        ("sample format".to_owned(), format_name(source.format).to_owned()),
    ];
    if let Some(bits) = source.bits {
        file.push(("bits a sample".to_owned(), bits.get().to_string()));
    }
    file.push(("rate".to_owned(), format!("{} Hz", source.rate.get())));
    file.push(("channels".to_owned(), source.channels.get().to_string()));
    if let Some(samples) = source.samples {
        file.push(("samples".to_owned(), samples.get().to_string()));
        if let Some(length) = length(samples, source.rate) {
            file.push(("length".to_owned(), length));
        }
    }
    let tags = source.tags.iter().map(|t| (t.name.as_str().to_owned(), t.value.as_str().to_owned())).collect();
    SourceText { line, file, tags }
}

/// The sample format of `encoding`.
const fn format_of(encoding: Encoding) -> SampleFormat {
    match encoding {
        Encoding::Int8 => SampleFormat::Int8,
        Encoding::Int16 => SampleFormat::Int16,
        Encoding::Int24 => SampleFormat::Int24,
        Encoding::Int32 => SampleFormat::Int32,
        Encoding::Float32 => SampleFormat::Float32,
        Encoding::Float64 => SampleFormat::Float64,
    }
}

/// `format` in words: `16-bit integer`, `32-bit float`; `unknown` for one a later version wrote.
const fn format_name(format: SampleFormat) -> &'static str {
    match format {
        SampleFormat::Unknown(_) => "unknown",
        SampleFormat::Int8 => "8-bit integer",
        SampleFormat::Int16 => "16-bit integer",
        SampleFormat::Int24 => "24-bit integer",
        SampleFormat::Int32 => "32-bit integer",
        SampleFormat::Float32 => "32-bit float",
        SampleFormat::Float64 => "64-bit float",
    }
}

/// The depth of a sample of `source` in a few words: the bits the file says, else its format's (`24-bit`); a float's
/// width and kind (`32-bit float`); the format's name for one a later version wrote that says no bits.
fn depth(source: &SoundSourceOwned) -> String {
    let bits = source.bits.map(|b| b.get());
    let width = match source.format {
        SampleFormat::Float32 | SampleFormat::Float64 => return format_name(source.format).to_owned(),
        SampleFormat::Int8 => 8,
        SampleFormat::Int16 => 16,
        SampleFormat::Int24 => 24,
        SampleFormat::Int32 => 32,
        SampleFormat::Unknown(_) => match bits {
            Some(bits) => bits,
            None => return format_name(source.format).to_owned(),
        },
    };
    format!("{}-bit", bits.unwrap_or(width))
}

/// A container by the name a person knows it by: `wave` is `WAV`, `ogg` is `Ogg`; any other in capitals.
fn container_name(container: &str) -> String {
    match container {
        "wave" => "WAV".to_owned(),
        "ogg" => "Ogg".to_owned(),
        "w64" => "Wave64".to_owned(),
        other => other.to_uppercase(),
    }
}

/// `rate` in the prefix that reads best, every digit kept and no trailing zeros: `48 kHz`, `44.1 kHz`, `800 Hz`.
fn rate_text(rate: Hz<u32>) -> String {
    Format::new().digits(Digits::All).value(rate.get(), &Hertz::EXPR).to_string()
}

/// How long `samples` at `rate` last, in seconds to the millisecond: `1.500 s`; none at a rate of 0.
fn length(samples: Count<Sample, u64>, rate: Hz<u32>) -> Option<String> {
    let seconds = Fraction::checked_new(i128::from(samples.get()), u128::from(rate.get()))?;
    let format = Format::new().digits(Digits::Decimals(LENGTH_DECIMALS)).prefix(Prefix::Unit);
    Some(format.value(seconds, &Second::EXPR).to_string())
}

/// `text` cut to at most `N` bytes, at a character's boundary.
pub fn cut<const N: usize>(text: &str) -> MaxLen<String, N> {
    let end = (0..=N.min(text.len())).rev().find(|&at| text.is_char_boundary(at)).unwrap_or(0);
    MaxLen::new(text.get(..end).unwrap_or_default().to_owned()).expect("cut to N bytes")
}

#[cfg(test)]
mod tests {
    use super::{cut, length, rate_text};
    use ww_si::{Count, Hz};

    #[test]
    fn a_rate_shows_in_kilohertz_without_trailing_zeros() {
        assert_eq!(rate_text(Hz::new(48_000)), "48 kHz");
        assert_eq!(rate_text(Hz::new(44_100)), "44.1 kHz");
        assert_eq!(rate_text(Hz::new(22_050)), "22.05 kHz");
        assert_eq!(rate_text(Hz::new(800)), "800 Hz");
    }

    #[test]
    fn a_length_shows_in_seconds_to_the_millisecond() {
        assert_eq!(length(Count::new(8_000), Hz::new(8_000)).as_deref(), Some("1.000 s"));
        assert_eq!(length(Count::new(66_150), Hz::new(44_100)).as_deref(), Some("1.500 s"));
        assert_eq!(length(Count::new(4_000), Hz::new(8_000)).as_deref(), Some("0.500 s"), "in seconds, not ms");
        assert_eq!(length(Count::new(1), Hz::new(0)), None);
    }

    #[test]
    fn a_long_text_is_cut_at_a_character() {
        assert_eq!(cut::<4>("abcdef").as_str(), "abcd");
        assert_eq!(cut::<4>("abcé").as_str(), "abc", "é takes two bytes");
    }
}
