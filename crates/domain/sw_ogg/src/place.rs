//! Where the samples of each page stand, by the positions the pages say.

use crate::head::Channels;
use exact_units::units::Sample;
use exact_units::{Count, Index};

/// Most samples of silence a file gets in the place of lost ones, all holes together: 87 s at 48 kHz. Past it the sound
/// closes up, so a page that says a wrong position does not fill the disk.
const SILENCE_MAX: Count<Sample, i64> = Count::new(1 << 22);

/// Where the samples of a stream stand.
#[derive(Debug)]
pub(crate) struct Place {
    channels: usize,
    /// Samples to leave out at the start; none for a stream whose pages may say a start before 0.
    pre_skip: Option<i64>,
    /// The position of the next sample.
    next: i64,
    /// The position of the first sample that is heard; none before the first page.
    origin: Option<i64>,
    /// The silence that may still be put in.
    silence: i64,
}

impl Place {
    /// The start of a stream of `channels`.
    pub(crate) fn new(channels: Channels, pre_skip: Option<Count<Sample, u16>>) -> Self {
        Self {
            channels: usize::from(channels.get()),
            pre_skip: pre_skip.map(|samples| i64::from(samples.get())),
            next: 0,
            origin: None,
            silence: SILENCE_MAX.get(),
        }
    }

    /// Goes back to before the first page.
    pub(crate) fn rewind(&mut self) {
        self.next = 0;
        self.origin = None;
        self.silence = SILENCE_MAX.get();
    }

    /// Cuts `out`, all that decoded of a page whose last sample ends at `granule`, to what is heard, and answers where its
    /// first sample stands; none where nothing is left. On the last page the samples past `granule` are padding.
    pub(crate) fn put(&mut self, (granule, is_last): (Option<i64>, bool), out: &mut Vec<f32>) -> Option<Index<Sample, u64>> {
        let decoded = i64::try_from(out.len() / self.channels).unwrap_or(i64::MAX);
        if decoded == 0 && granule.is_none() {
            return None;
        }
        let begins = granule.map(|granule| granule.saturating_sub(decoded));
        if self.origin.is_none() {
            self.begin(begins.unwrap_or(0), is_last);
        }
        self.pass_hole(begins.unwrap_or(self.next));

        let start = self.next;
        let mut end = start.saturating_add(decoded);
        if let Some(granule) = granule.filter(|_| is_last) {
            end = end.min(granule.max(start));
        }
        self.next = end;
        let origin = self.origin.unwrap_or(0);
        let unheard = origin.saturating_sub(start).clamp(0, end - start);
        out.truncate(self.values(Count::new(end - start)));
        out.drain(..self.values(Count::new(unheard)));
        let first = u64::try_from(start.saturating_add(unheard).saturating_sub(origin)).ok()?;
        (!out.is_empty()).then(|| Index::new(first))
    }

    /// The samples from the first one heard to position `granule`; none before the first page or where there are none.
    pub(crate) fn samples_to(&self, granule: i64) -> Option<Count<Sample, u64>> {
        let samples = granule.checked_sub(self.origin?)?;
        u64::try_from(samples).ok().filter(|samples| *samples > 0).map(Count::new)
    }

    /// Takes the first page, whose samples begin at `begins`. One that is also the last says where the sound ends, so there
    /// its samples begin at 0 at the earliest; so do those of Opus, which has its pre-skip for that.
    fn begin(&mut self, begins: i64, is_last: bool) {
        let is_from_zero = is_last || self.pre_skip.is_some();
        self.next = if is_from_zero { begins.max(0) } else { begins };
        self.origin = Some(self.next.max(0).saturating_add(self.pre_skip.unwrap_or(0)));
    }

    /// Goes on to `begins` where that is later: what lies between is lost.
    fn pass_hole(&mut self, begins: i64) {
        let hole = begins.saturating_sub(self.next).max(0);
        let silent = hole.min(self.silence);
        self.silence -= silent;
        self.next = self.next.saturating_add(hole);
        self.origin = self.origin.map(|origin| origin.saturating_add(hole - silent));
    }

    /// The values of `samples`, one a channel.
    fn values(&self, samples: Count<Sample, i64>) -> usize {
        usize::try_from(samples.get()).unwrap_or(0).saturating_mul(self.channels)
    }
}

#[cfg(test)]
mod tests {
    use super::{Channels, Place, SILENCE_MAX};
    use exact_units::Count;

    /// Puts pages of (samples decoded, position, whether the last) one after the other: where what is left of each begins,
    /// and how much it is.
    fn put(pre_skip: Option<u16>, pages: &[(usize, i64, bool)]) -> Vec<Option<(u64, usize)>> {
        let mut place = Place::new(Channels::bounded(2), pre_skip.map(Count::new));
        let one = |(decoded, granule, is_last): &(usize, i64, bool)| {
            let mut out = vec![0.5; decoded * 2];
            let granule = Some(*granule).filter(|granule| *granule >= 0);
            let first = place.put((granule, *is_last), &mut out)?;
            Some((first.get(), out.len() / 2))
        };
        pages.iter().map(one).collect()
    }

    #[test]
    fn the_pre_skip_is_left_out_and_the_end_is_trimmed() {
        assert_eq!(put(Some(312), &[(960, 960, false), (960, 1500, true)]), [Some((0, 648)), Some((648, 540))]);
        assert_eq!(put(Some(312), &[(1920, 1500, true)]), [Some((0, 1188))], "one page is both");
        assert_eq!(put(Some(1000), &[(960, 960, false), (960, 1920, true)]), [None, Some((0, 920))], "over two pages");
    }

    #[test]
    fn a_vorbis_stream_may_begin_before_zero() {
        assert_eq!(put(None, &[(1024, 1000, false), (512, 1512, false)]), [Some((0, 1000)), Some((1000, 512))]);
        assert_eq!(put(None, &[(1024, 1000, true)]), [Some((0, 1000))], "on the last page the end is cut");
        assert_eq!(put(None, &[(0, 0, false), (512, 512, false)]), [None, Some((0, 512))], "a page of the first packet");
    }

    #[test]
    fn a_stream_cut_from_a_longer_one_begins_at_its_own_start() {
        assert_eq!(put(Some(100), &[(960, 96_000, false), (960, 96_960, true)]), [Some((0, 860)), Some((860, 960))]);
        assert_eq!(put(None, &[(500, 5_000, false)]), [Some((0, 500))]);
    }

    #[test]
    fn lost_pages_leave_a_hole_of_their_length() {
        assert_eq!(put(None, &[(100, 100, false), (100, 500, false)]), [Some((0, 100)), Some((400, 100))]);
        assert_eq!(put(None, &[(100, 100, false), (100, -1, false)]), [Some((0, 100)), Some((100, 100))], "no position");
        assert_eq!(put(None, &[(100, 100, false), (100, 50, false)]), [Some((0, 100)), Some((100, 100))], "never back");
    }

    #[test]
    fn silence_is_bounded() {
        let far = put(None, &[(100, 100, false), (100, i64::MAX, false), (100, i64::MAX, false)]);
        let first = 100 + u64::try_from(SILENCE_MAX.get()).expect("positive");
        assert_eq!(far, [Some((0, 100)), Some((first, 100)), None], "the clock of the file ends there");
    }
}
