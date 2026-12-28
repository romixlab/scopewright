//! When the sound of a track is played: its clock, and which of its samples are not the encoder's.

use super::boxes::{Found, read_child};
use super::entry::Entry;
use super::{BOX_MAX, CONTAINER};
use crate::coded::Kept;
use crate::error::SoundFileError;
use crate::input::{Input, be32, be64};
use core::num::NonZeroU32;
use exact_units::Count;
use exact_units::units::{Cycle, Sample};

/// The times of a track.
#[derive(Debug)]
pub(super) struct Times {
    /// Whether the track counts in samples; else its packets are of `samples` each.
    pub(super) is_in_samples: bool,
    /// Samples of a packet.
    pub(super) samples: Count<Sample, u32>,
    /// The part of the track that is played; none where it does not say, or plays several.
    edit: Option<Edit>,
}

/// A part of a track, in its samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Edit {
    first: Count<Sample, u64>,
    /// None for all that follows.
    samples: Option<Count<Sample, u64>>,
    /// The samples of a tick of the clock its length is told in.
    tick: Count<Sample, u64>,
}

impl Times {
    /// The times of the `track` of `movie`, whose inside is `media` and whose sound is stored as `entry` says.
    pub(super) fn read(input: &mut Input, (movie, track, media): (Found, Found, Found), entry: &Entry) -> Result<Self, SoundFileError> {
        let rate = entry.shape.rate;
        let wrong = || SoundFileError::header(CONTAINER, "it has no clock");
        let clock = read_child(input, media, *b"mdhd", BOX_MAX)?.and_then(|head| scale(&head)).ok_or_else(wrong)?;
        let film = read_child(input, movie, *b"mvhd", BOX_MAX)?.and_then(|head| scale(&head)).ok_or_else(wrong)?;
        let list = match super::path(input, track, &[*b"edts"])? {
            Some(edits) => read_child(input, edits, *b"elst", BOX_MAX)?,
            None => None,
        };
        let edit = list.and_then(|list| edit(&list, rate, (clock, film)));
        Ok(Self { is_in_samples: clock == rate, samples: entry.samples, edit })
    }

    /// Which of the `total` samples of the track are played; none where it does not say.
    pub(super) fn kept(&self, total: Count<Sample, u64>) -> Option<Kept> {
        let edit = self.edit?;
        let skipped = edit.first.min(total);
        let rest = total - skipped;
        // its length is rounded to a tick: one that ends within a tick of the last packet ends with it
        let samples = edit.samples.map_or(rest, |samples| {
            if rest.get().abs_diff(samples.get()) <= edit.tick.get() {
                rest
            } else {
                samples.min(rest)
            }
        });
        Some(Kept { skipped, samples: Some(samples) })
    }
}

/// The ticks a second of the clock whose box, `mvhd` or `mdhd`, is `head`.
fn scale(head: &[u8]) -> Option<NonZeroU32> {
    let at = if head.first() == Some(&1) { 20 } else { 12 };
    be32(head, at).and_then(NonZeroU32::new)
}

/// `ticks` of a clock of `scale`, in samples of `rate`, to the nearest.
fn in_samples(ticks: Count<Cycle, u64>, scale: NonZeroU32, rate: NonZeroU32) -> Count<Sample, u64> {
    let scale = u128::from(scale.get());
    let samples = (u128::from(ticks.get()) * u128::from(rate.get()) + scale / 2) / scale;
    Count::new(u64::try_from(samples).unwrap_or(u64::MAX))
}

/// The one part of a track of `rate` that `list`, an `elst`, plays. Its places are told in the track's `clock`, its lengths
/// in that of the `film`.
fn edit(list: &[u8], rate: NonZeroU32, (clock, film): (NonZeroU32, NonZeroU32)) -> Option<Edit> {
    let is_long = list.first() == Some(&1);
    let count = be32(list, 4)?;
    let len = if is_long { 20 } else { 12 };
    let entries = list.get(8..)?.chunks_exact(len).take(count as usize);
    let mut played = entries.filter_map(|entry| edit_entry(entry, is_long));
    let (ticks, first) = played.next()?;
    if played.next().is_some() {
        return None;
    }
    Some(Edit {
        first: in_samples(Count::new(first), clock, rate),
        samples: (ticks > 0).then(|| in_samples(Count::new(ticks), film, rate)),
        tick: Count::new(u64::from(rate.get().div_ceil(film.get()))),
    })
}

/// The length and the place that `entry` of an `elst` plays; none for a pause. In the long form (`is_long`) each takes 64 bits.
fn edit_entry(entry: &[u8], is_long: bool) -> Option<(u64, u64)> {
    let (ticks, first) = if is_long {
        (be64(entry, 0)?, be64(entry, 8)?)
    } else {
        // the sign of -1 is kept
        (u64::from(be32(entry, 0)?), i64::from(be32(entry, 4)?.cast_signed()) as u64)
    };
    // a pause plays nothing: its place is -1
    i64::try_from(first).ok().map(|_| (ticks, first))
}

/// Which of the `total` samples are the file's own, as the tag `iTunSMPB` of iTunes says: hexadecimal numbers, after a
/// first one the samples before, those after and those of the sound.
pub(super) fn of_itunes(text: &str, total: Count<Sample, u64>) -> Option<Kept> {
    let mut numbers = text.split_ascii_whitespace().skip(1).map(|number| u64::from_str_radix(number, 16).ok());
    let (before, _after, samples) = (numbers.next()??, numbers.next()??, numbers.next()??);
    let rest = total.get().checked_sub(before)?;
    // a tag that no longer fits, of a file cut or joined later, says nothing
    (samples > 0 && samples <= rest).then_some(Kept { skipped: Count::new(before), samples: Some(Count::new(samples)) })
}

#[cfg(test)]
mod tests {
    use super::{Times, edit, of_itunes};
    use crate::coded::Kept;
    use core::num::NonZeroU32;
    use exact_units::Count;

    const RATE: NonZeroU32 = NonZeroU32::new(44_100).expect("not zero");
    const MILLIS: NonZeroU32 = NonZeroU32::new(1000).expect("not zero");

    const fn kept(skipped: u64, samples: u64) -> Kept {
        Kept { skipped: Count::new(skipped), samples: Some(Count::new(samples)) }
    }

    /// What the entries of a list keep of 12 packets of 1024 samples.
    fn played(entries: &[(u32, i32)], film: NonZeroU32) -> Option<Kept> {
        let head = [&[0; 4][..], &(entries.len() as u32).to_be_bytes()].concat();
        let entries = entries.iter().map(|(len, at)| [&len.to_be_bytes()[..], &at.to_be_bytes(), &[0, 1, 0, 0]].concat());
        let list = [head, entries.collect::<Vec<_>>().concat()].concat();
        let times = Times {
            is_in_samples: true,
            samples: Count::new(1024),
            edit: edit(&list, RATE, (RATE, film)),
        };
        times.kept(Count::new(12_288))
    }

    #[test]
    fn an_edit_list_cuts_what_the_encoder_added() {
        assert_eq!(played(&[(11_025, 1024)], RATE), Some(kept(1024, 11_025)));
        assert_eq!(played(&[(250, 1024)], MILLIS), Some(kept(1024, 11_025)));
        assert_eq!(played(&[(255, 1024)], MILLIS), Some(kept(1024, 11_264)), "within a tick of the end");
        assert_eq!(played(&[(100, -1), (0, 1024)], MILLIS), Some(kept(1024, 11_264)), "a pause, then all");
        assert_eq!(played(&[(9000, 20_000)], RATE), Some(kept(12_288, 0)), "a list that lies");
        assert_eq!(played(&[(10, 0), (10, 90)], RATE), None, "several parts");
        assert_eq!(played(&[], RATE), None);
    }

    #[test]
    fn the_tag_of_itunes_says_the_samples_that_count() {
        let tag = |samples: &str| format!(" 00000000 00000840 00000114 {samples} 00000000 00000000");
        let total = Count::new(12_288);
        assert_eq!(of_itunes(&tag("00000000000026AC"), total), Some(kept(2112, 9900)));
        for wrong in ["0000000000003000", "0000000000000000", "x", ""] {
            assert_eq!(of_itunes(&tag(wrong), total), None, "{wrong}");
        }
    }
}
