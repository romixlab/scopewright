//! The samples of a sound file written on its track, its damaged parts as gaps.

use eventfull_reader_module::{FeedSample, Recording, Result as ReadResult, too_large};
use sw_sound_files::{SampleValue, SoundFile, SoundFileError};
use ww_si::units::{Item, Sample};
use ww_si::{Bytes, Count, Index, Ppm};

use crate::SOUND;
use crate::blocks::Blocks;
use crate::sound::lacking;

/// Most samples a file may hold, each with every channel: 2^32, over six hours at 192 kHz.
const SAMPLES_MAX: Count<Sample, u64> = Count::new(1 << 32);
/// Most steps without a sample before the work rests: a step may read 64 MiB of junk, or decode for nothing.
const QUIET_STEPS_MAX: Count<Item, u32> = Count::new(8);
/// How much further the work is when it says so again.
const PROGRESS_STEP: Ppm<u32> = Ppm::new(10_000);
/// All of the work.
const ALL: Ppm<u32> = Ppm::new(1_000_000);
/// Most gaps that are named with their place.
const GAPS_NAMED_MAX: usize = 10;

/// Where the samples of a file must end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limit {
    samples: Count<Sample, u64>,
    /// The file states them, so each is there, a gap, or missing at the end.
    is_stated: bool,
}

impl Limit {
    /// That of `file`.
    ///
    /// # Errors
    ///
    /// It states more than [SAMPLES_MAX].
    pub(crate) fn of(file: &SoundFile) -> ReadResult<Self> {
        match file.head().samples {
            Some(samples) if samples > SAMPLES_MAX => Err(over()),
            Some(samples) => Ok(Self { samples, is_stated: true }),
            None => Ok(Self { samples: SAMPLES_MAX, is_stated: false }),
        }
    }
}

/// The error of a file with more than [SAMPLES_MAX].
fn over() -> eventfull_reader_module::tables::JobErrorOwned {
    too_large(format!(
        "The file holds more than {} samples, the most that is read. Cut it into shorter ones.",
        SAMPLES_MAX.get()
    ))
}

/// What came of a file.
#[derive(Debug, Default)]
pub(crate) struct Poured {
    /// The sample after the last one, gaps counted.
    pub(crate) end: Index<Sample, u64>,
    /// The file is cut, and has fewer samples than it states.
    pub(crate) is_short: bool,
    /// The file has more samples than it states.
    pub(crate) is_over: bool,
    pub(crate) gaps: Gaps,
}

/// The parts of a sound that are missing.
#[derive(Debug, Default)]
pub(crate) struct Gaps {
    pub(crate) count: Count<Item, u64>,
    /// The samples they hold.
    pub(crate) samples: Count<Sample, u64>,
    /// Where the last one ends: one that begins there is the same.
    end: Index<Sample, u64>,
    /// Where the first [GAPS_NAMED_MAX] begin.
    pub(crate) first: Vec<Index<Sample, u64>>,
}

impl Gaps {
    /// Takes in a gap of `samples` at `at`.
    pub(crate) fn add(&mut self, at: Index<Sample, u64>, samples: Count<Sample, u64>) {
        let goes_on = self.count.get() > 0 && at == self.end;
        self.end = Index::new(at.get().saturating_add(samples.get()));
        self.samples = Count::new(self.samples.get().saturating_add(samples.get()));
        if goes_on {
            return;
        }
        self.count = Count::new(self.count.get().saturating_add(1));
        if self.first.len() < GAPS_NAMED_MAX {
            self.first.push(at);
        }
    }
}

/// Where a block goes: a gap before it, and which of its samples are written.
#[derive(Debug, PartialEq, Eq)]
struct Placed {
    gap: u64,
    from: u64,
    to: u64,
    /// Samples past the limit are left out.
    is_over: bool,
}

/// Places a block of `len` samples that begins at sample `first`, where `written` samples are written and none goes past
/// `limit`.
fn placed(first: u64, len: u64, (written, limit): (u64, u64)) -> Placed {
    let end = first.saturating_add(len);
    let start = first.clamp(written, limit.max(written));
    let last = end.clamp(start, limit.max(start));
    let from = (start - first.min(start)).min(len);
    Placed {
        gap: start - written,
        from,
        to: from + (last - start).min(len - from),
        is_over: len > 0 && end > limit,
    }
}

/// Writes the samples of `file` as `T` on the track [SOUND] of `out`, and gets the bytes it lacks for `blocks`.
///
/// # Errors
///
/// The file does not read, or holds more than [SAMPLES_MAX] samples and does not say so.
pub(crate) async fn pour<T: SampleValue + FeedSample>(
    out: &mut Recording<'_>,
    (file, blocks): (&mut SoundFile, &Blocks),
    limit: Limit,
) -> ReadResult<Poured> {
    let channels = usize::from(file.head().shape.channels.get());
    let (mut poured, mut pace) = (Poured::default(), Pace::default());
    let mut block: Vec<T> = Vec::new();
    while !poured.is_over {
        match file.next_block(&mut block) {
            Ok(Some(first)) => {
                let is_quiet = write(out, &mut poured, (first, &block, channels), limit).await?;
                if let Some(done) = pace.step(is_quiet, blocks.size()) {
                    out.rest(Some(done)).await;
                }
            }
            Ok(None) => break,
            Err(error) => {
                pace.reach(&error);
                get(out, blocks, &error).await?;
            }
        }
    }
    let is_cut = file.damage().is_cut;
    end(out, (&mut poured, limit), is_cut).await?;
    Ok(poured)
}

/// Writes `block`, whose first sample is `first`, each of `channels` numbers, and the gap before it. Whether that was nothing.
async fn write<T: FeedSample>(
    out: &mut Recording<'_>,
    poured: &mut Poured,
    (first, block, channels): (Index<Sample, u64>, &[T], usize),
    limit: Limit,
) -> ReadResult<bool> {
    let len = (block.len() / channels) as u64;
    let place = placed(first.get(), len, (poured.end.get(), limit.samples.get()));
    skip(out, poured, Count::new(place.gap)).await?;
    let values = block.get(place.from as usize * channels..place.to as usize * channels).unwrap_or_default();
    if !values.is_empty() {
        out.samples(SOUND, values).await?;
    }
    poured.end = Index::new(poured.end.get() + (place.to - place.from));
    poured.is_over = place.is_over;
    Ok(place.gap == 0 && values.is_empty())
}

/// Gets the bytes a step lacks, as its `error` says, for `blocks`.
async fn get(out: &mut Recording<'_>, blocks: &Blocks, error: &SoundFileError) -> ReadResult<()> {
    for range in lacking(blocks, error)? {
        let bytes = out.bytes(range.start, range.end - range.start).await?;
        blocks.put(range.start, bytes);
    }
    Ok(())
}

/// Ends the sound: the samples a file states and does not have are missing where it `is_cut`, else a gap.
async fn end(out: &mut Recording<'_>, (poured, limit): (&mut Poured, Limit), is_cut: bool) -> ReadResult<()> {
    if !limit.is_stated {
        return if poured.is_over { Err(over()) } else { Ok(()) };
    }
    let missing = limit.samples.get() - poured.end.get();
    if missing > 0 && is_cut {
        poured.is_short = true;
        return Ok(());
    }
    skip(out, poured, Count::new(missing)).await
}

/// Writes a gap of `samples`, where there are any.
async fn skip(out: &mut Recording<'_>, poured: &mut Poured, samples: Count<Sample, u64>) -> ReadResult<()> {
    if samples.get() == 0 {
        return Ok(());
    }
    out.gap(SOUND, samples.get()).await?;
    poured.gaps.add(poured.end, samples);
    poured.end = Index::new(poured.end.get() + samples.get());
    Ok(())
}

/// When a work rests, and how far it is by the bytes it asked for.
#[derive(Debug, Default)]
struct Pace {
    /// The end of the furthest bytes asked for.
    reached: Bytes<u64>,
    told: Ppm<u32>,
    /// The steps without a sample since the last rest or sample.
    quiet: Count<Item, u32>,
}

impl Pace {
    /// Takes in the bytes a step asks for.
    fn reach(&mut self, error: &SoundFileError) {
        if let SoundFileError::Wanted { at, len } = error {
            self.reached = self.reached.max(Bytes::new(at.get().saturating_add(u64::from(len.get()))));
        }
    }

    /// Takes in a step of a file of `size`, which gave nothing where it `is_quiet`: how much is done, where it is time to
    /// rest.
    fn step(&mut self, is_quiet: bool, size: Bytes<u64>) -> Option<Ppm<u32>> {
        self.quiet = Count::new(if is_quiet { self.quiet.get() + 1 } else { 0 });
        let done = u128::from(self.reached.get()) * u128::from(ALL.get()) / u128::from(size.get().max(1));
        let done = u32::try_from(done).map_or(ALL, |done| Ppm::new(done).min(ALL));
        let is_further = done.get() >= self.told.get().saturating_add(PROGRESS_STEP.get());
        if !is_further && self.quiet < QUIET_STEPS_MAX {
            return None;
        }
        self.quiet = Count::new(0);
        self.told = done;
        Some(done)
    }
}

#[cfg(test)]
mod tests {
    use super::{Pace, Placed, placed};
    use sw_sound_files::SoundFileError;
    use ww_si::{Bytes, Ppm};

    /// The gap, the samples written of the block, and whether some go past the limit of 100.
    fn of(first: u64, len: u64, written: u64) -> (u64, core::ops::Range<u64>, bool) {
        let Placed { gap, from, to, is_over } = placed(first, len, (written, 100));
        (gap, from..to, is_over)
    }

    #[test]
    fn a_block_goes_to_its_place_and_not_past_the_limit() {
        assert_eq!(of(0, 10, 0), (0, 0..10, false));
        assert_eq!(of(30, 10, 10), (20, 0..10, false), "a gap before it");
        assert_eq!(of(90, 10, 90), (0, 0..10, false), "up to the limit");
        assert_eq!(of(95, 10, 90), (5, 0..5, true));
        assert_eq!(of(200, 10, 90), (10, 0..0, true), "all of it past the limit");
        assert_eq!(of(20, 0, 10), (10, 0..0, false), "an empty one after a hole");
        assert_eq!(of(5, 10, 10), (0, 5..10, false), "nothing is written twice");
        assert_eq!(of(0, 10, 50), (0, 10..10, false));
        assert_eq!(of(u64::MAX, 10, 100), (0, 0..0, true));
    }

    #[test]
    fn a_work_rests_when_it_gives_nothing_for_long_or_is_further() {
        let mut pace = Pace::default();
        let size = Bytes::new(1000);
        for _ in 0..7 {
            assert_eq!(pace.step(true, size), None);
        }
        assert_eq!(pace.step(true, size), Some(Ppm::new(0)));
        assert_eq!(pace.step(true, size), None, "it counts anew");
        pace.reach(&SoundFileError::Wanted { at: Bytes::new(400), len: Bytes::new(100) });
        assert_eq!(pace.step(false, size), Some(Ppm::new(500_000)));
        assert_eq!(pace.step(false, size), None);
        pace.reach(&SoundFileError::Wanted { at: Bytes::new(990), len: Bytes::new(100) });
        assert_eq!(pace.step(false, size), Some(Ppm::new(1_000_000)), "never more than all");
    }
}
