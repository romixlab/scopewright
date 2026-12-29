//! What a sound file says of its sound, and what of it was left out.

use eventfull_sound::SoundShape;
use exact_units::units::{Bit, Item, Sample};
use exact_units::{Bytes, Count};

/// Most bytes of what [Damage::text] says: a job's phase holds them after `read, but `.
const TEXT_LEN_MAX: usize = 54;

/// How the samples of a file come out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Encoding {
    /// Integers of 8 bits or fewer.
    Int8,
    /// Integers of 9 to 16 bits.
    Int16,
    /// Integers of 17 to 24 bits.
    Int24,
    /// Integers of 25 to 32 bits.
    Int32,
    /// 32-bit floats.
    Float32,
    /// 64-bit floats.
    Float64,
}

impl Encoding {
    /// The narrowest one of integers that holds `bits`.
    pub(crate) const fn of_bits(bits: Count<Bit, u32>) -> Self {
        match bits.get() {
            0..=8 => Self::Int8,
            9..=16 => Self::Int16,
            17..=24 => Self::Int24,
            _ => Self::Int32,
        }
    }
}

/// What a sound file says of its sound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// The container by a short name: `wave`, `flac`, `ogg`, `rf64`, `w64`, `aiff`, `caf`, `mp4`, `mp3`, `raw`.
    pub container: &'static str,
    /// The codec by a short name: `pcm_s24le`, `flac`, `opus`, `mp3`, `aac`, `alac`.
    pub codec: &'static str,
    /// Bits a sample as the file stores it; none where it does not say.
    pub bits: Option<Count<Bit, u32>>,
    /// How its samples come out; those of a lossy codec as floats.
    pub encoding: Encoding,
    /// Its rate and channels.
    pub shape: SoundShape,
    /// Its samples, each with every channel, without those an encoder added; none where the file does not say.
    pub samples: Option<Count<Sample, u64>>,
    /// What became of the silence an encoder added.
    pub ends: Ends,
    /// Its tags, name and value: a known one by a plain name (`title`, `date`), any other by its key.
    pub tags: Vec<(String, String)>,
}

/// What became of the silence an encoder puts before and after the sound.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ends {
    /// The format adds none.
    Whole,
    /// The file says how much there is, and it is left out.
    Cut,
    /// The file does not say how much there is: it is still there.
    Unknown,
}

/// What of a file was left out so far.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Damage {
    /// Bytes that belong to no sound.
    pub skipped: Bytes<u64>,
    /// Places where sound is missing or does not decode.
    pub losses: Count<Item, u64>,
    /// The file ends before its sound does.
    pub is_cut: bool,
    /// It holds more sounds than the one read.
    pub has_more: bool,
    /// It holds a film's picture.
    pub has_picture: bool,
}

impl Damage {
    /// Whether parts between the first and the last sample are missing.
    pub fn has_holes(&self) -> bool {
        self.skipped.get() > 0 || self.losses.get() > 0
    }

    /// Counts one more place where sound is missing.
    pub(crate) fn lose(&mut self) {
        self.losses = Count::new(self.losses.get().saturating_add(1));
    }

    /// Counts `len` more bytes that belong to no sound.
    pub(crate) fn skip(&mut self, len: u64) {
        self.skipped = Bytes::new(self.skipped.get().saturating_add(len));
    }

    /// What was left out, and what `ends` leaves in, in a few words that go on "read, but": at most 54 bytes, so the first
    /// things only. None for a whole file.
    pub(crate) fn text(self, ends: Ends) -> Option<String> {
        let parts = [
            (self.has_holes(), "damaged parts are left out"),
            (self.is_cut, "its end may be missing"),
            (self.has_more, "it holds more sounds"),
            (self.has_picture, "its picture is left out"),
            (ends == Ends::Unknown, "an encoder's silence may surround it"),
        ];
        joined(parts.into_iter().filter_map(|(is_so, part)| is_so.then_some(part)))
    }
}

/// `parts` in one text of at most [TEXT_LEN_MAX] bytes, so the first only; None without any.
pub(crate) fn joined<'a>(parts: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut text = String::new();
    for part in parts {
        let and = if text.is_empty() { "" } else { " and " };
        if text.len() + and.len() + part.len() > TEXT_LEN_MAX {
            break;
        }
        text.push_str(and);
        text.push_str(part);
    }
    (!text.is_empty()).then_some(text)
}

impl From<sw_ogg::Damage> for Damage {
    fn from(damage: sw_ogg::Damage) -> Self {
        Self {
            skipped: damage.skipped,
            losses: damage.losses,
            is_cut: damage.is_cut,
            has_more: damage.has_more,
            has_picture: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Damage, Ends, TEXT_LEN_MAX};

    #[test]
    fn what_is_missing_fits_a_jobs_phase() {
        let mut damage = Damage::default();
        assert_eq!(damage.text(Ends::Whole), None);
        assert_eq!(damage.text(Ends::Unknown).as_deref(), Some("an encoder's silence may surround it"));
        damage.has_more = true;
        assert_eq!(damage.text(Ends::Whole).as_deref(), Some("it holds more sounds"));
        damage.is_cut = true;
        damage.has_picture = true;
        damage.lose();
        let text = damage.text(Ends::Unknown).expect("damaged");
        assert_eq!(text, "damaged parts are left out and its end may be missing");
        assert!(text.len() <= TEXT_LEN_MAX, "a phase takes 64 bytes, and `read, but ` 10 of them");
    }
}
