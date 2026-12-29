//! What a reader found in a sound file, as an import needs it.

use crate::{MadeSource, SoundError, Stored};
use eventfull_core::{ItemsOwned, TrackKindOwned, TypedItemOwned};
use eventfull_reader_api::{Amount, FoundOwned, RecordingOwned};
use eventfull_sound::{AudioInfo, SoundShape};
use eventfull_time::{Clock, Tick, Ticks};
use std::num::{NonZeroU16, NonZeroU32};
use sw_items::sound::SoundSourceOwned;
use sw_items::tape::is_date;
use sw_sound_files::written::written_time;
use ww_si::units::{Byte, Sample};
use ww_si::{Count, Nanos};
use ww_tape::{ClockNum, TrackNum};

/// The length of a day in words: a tag of the origination that has no more says no time.
const DAY_LEN: usize = 10;

/// A sound file as a reader found it: one recording with one track of samples.
#[derive(Debug, Clone)]
pub struct FoundSound {
    pub(super) recording: RecordingOwned,
    pub(super) track: TrackNum,
    pub(super) clock: ClockNum,
    pub(super) shape: SoundShape,
    pub(super) stored: Stored,
}

impl FoundSound {
    /// The sound in what was `found`.
    ///
    /// # Errors
    ///
    /// [SoundError::NotSound] where it is anything else than one recording with one track of samples.
    pub fn of(found: &FoundOwned) -> Result<Self, SoundError> {
        let not = SoundError::NotSound;
        let ([recording], []) = (&found.recordings[..], &found.parts[..]) else {
            return Err(not("the file holds something else than one sound"));
        };
        let ([track], [clock]) = (&recording.tracks[..], &recording.clocks[..]) else {
            return Err(not("the file holds more than one track"));
        };
        let TrackKindOwned::Series(grid) = &track.def.kind else {
            return Err(not("not a series"));
        };
        let ItemsOwned::Numbers { element, .. } = &track.def.items else {
            return Err(not("its samples are no numbers"));
        };
        let channels = u16::try_from(grid.channels.0).ok().and_then(NonZeroU16::new);
        let per_second = Clock::try_from(&clock.clock).ok().and_then(|clock| clock.ticks_per_second());
        let rate = per_second.and_then(|ticks| ticks.checked_div(grid.period)).map(|rate| rate.parts());
        let rate = rate.filter(|(_, whole)| *whole == 1).and_then(|(rate, _)| u32::try_from(rate).ok());
        Ok(Self {
            track: track.def.number,
            clock: clock.number,
            shape: SoundShape {
                rate: rate.and_then(NonZeroU32::new).ok_or(not("its rate is no whole number of hertz"))?,
                channels: channels.ok_or(not("its channels are more than a sound has"))?,
            },
            stored: Stored::of_element(element)?,
            recording: recording.clone(),
        })
    }

    /// Its samples a second and its channels.
    pub fn shape(&self) -> SoundShape {
        self.shape
    }

    /// Its rate and channels, and its length where the file states it.
    pub(super) fn info(&self) -> AudioInfo {
        let samples = self.samples().and_then(|samples| i64::try_from(samples.get()).ok());
        let end = samples.and_then(|samples| self.shape.tick_of(Tick(0), samples));
        AudioInfo {
            rate: self.shape.rate,
            channels: self.shape.channels,
            length: end.map(|end| Ticks(end.0)),
        }
    }

    /// How it stores a sample.
    pub fn stored(&self) -> Stored {
        self.stored
    }

    /// Its samples, each with every channel, where the file states them.
    pub fn samples(&self) -> Option<Count<Sample, u64>> {
        match self.recording.tracks.first()?.amount? {
            Amount::Stated(samples) => Some(Count::new(samples)),
            _ => None,
        }
    }

    /// The bytes its samples take on a track that stores them as `stored`, or about as many where the file does not state
    /// them; `None` where nothing tells.
    pub fn bytes_as(&self, stored: Stored) -> Option<Count<Byte, u64>> {
        let (Amount::Stated(samples) | Amount::About(samples)) = self.recording.tracks.first()?.amount? else {
            return None;
        };
        let values = samples.checked_mul(u64::from(self.shape.channels.get()))?;
        values.checked_mul(stored.width()).map(Count::new)
    }

    /// What the file says of itself, for the record of its run (FILE-6).
    pub fn about(&self) -> Option<&TypedItemOwned> {
        self.recording.about.as_ref()
    }

    /// When the file says that it was made, as UTC since the Unix epoch, and what says so: the origination of a Broadcast
    /// WAV, else the creation date of a WAV or the date of a FLAC file. One before
    /// [DATED_FROM](sw_items::tape::DATED_FROM) counts as none (FILE-13).
    pub fn made(&self) -> Option<(Nanos<i64>, MadeSource)> {
        made_of(&crate::source_of_item(self.about()?)?)
    }
}

/// When the file that says `source` of itself was made.
fn made_of(source: &SoundSourceOwned) -> Option<(Nanos<i64>, MadeSource)> {
    let at = |name: &str| {
        let tag = source.tags.iter().find(|tag| tag.name.as_str().eq_ignore_ascii_case(name))?;
        let value = tag.value.as_str().trim();
        Some((written_time(value).filter(is_date)?, value.len() > DAY_LEN))
    };
    let dated = |source: MadeSource| at("date").map(|(at, _)| (at, source));
    match source.container.as_str() {
        "wave" | "rf64" => {
            // the day alone says no origination
            let origination = at("origination").filter(|(_, has_time)| *has_time);
            origination.map(|(at, _)| (at, MadeSource::Bext)).or_else(|| dated(MadeSource::ListInfo))
        }
        "flac" => dated(MadeSource::FlacTag),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::made_of;
    use crate::MadeSource;
    use sw_items::sound::{SampleFormat, SoundSourceOwned, SoundTagOwned};
    use ww_api::prelude::MaxLen;
    use ww_si::{Count, Hz};

    fn said(container: &str, tags: &[(&str, &str)]) -> Option<(i64, MadeSource)> {
        let tags = tags.iter().map(|(name, value)| SoundTagOwned {
            name: MaxLen::new((*name).to_owned()).expect("short"),
            value: MaxLen::new((*value).to_owned()).expect("short"),
        });
        let source = SoundSourceOwned {
            rate: Hz::new(48_000),
            channels: Count::new(1),
            format: SampleFormat::Int16,
            bits: None,
            samples: None,
            container: MaxLen::new(container.to_owned()).expect("short"),
            codec: MaxLen::new("pcm".to_owned()).expect("short"),
            tags: MaxLen::new(tags.collect::<Vec<_>>()).expect("few"),
        };
        made_of(&source).map(|(at, source)| (at.get() / 1_000_000_000, source))
    }

    #[test]
    fn the_tag_that_dates_a_file_is_told_apart() {
        let both = [("date", "2025-01-01"), ("origination", "2026-12-17 13:25:00")];
        assert_eq!(said("wave", &both), Some((1_797_513_900, MadeSource::Bext)));
        assert_eq!(said("wave", &both[..1]), Some((1_735_689_600, MadeSource::ListInfo)), "at midnight");
        assert_eq!(said("flac", &[("DATE", "2026-12-17T13:25:00")]), Some((1_797_513_900, MadeSource::FlacTag)));
        assert_eq!(said("mp3", &both[..1]), None, "the date of a release");
        assert_eq!(said("wave", &[("origination", "1970-01-01 00:00:07")]), None, "a clock nobody set");
    }
}
