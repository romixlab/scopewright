//! What an analysis reads: a series track of numbers, whatever wrote it (TL-307): a sound, one channel split off
//! another track, an ADC. Every analysis and view that takes series asks [Series::of] what a track holds, so none
//! keeps a list of sources or element types of its own.

use eventfull_core::{ItemsOwned, RunId, TrackId, TrackKindOwned};
use eventfull_store::Store;
use ww_si::Count;
use ww_si::exact_units::Ratio64;
use ww_si::units::Item;
use ww_tape::ElementDesc;
use ww_tape::samples::Scalar;

/// A series track, as an analysis reads it: its samples stand on a grid of time, and it is no grid of cells such as a
/// spectrogram.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    /// The track's label.
    pub label: String,
    /// Its channels.
    pub channels: Count<Item, u32>,
    /// Its samples a second; `None` for a clock its run does not describe.
    pub rate: Option<Ratio64>,
    /// How a sample of a channel is stored.
    pub element: ElementDesc,
    /// Whether the project holds its samples, not a media file beside it: the producers read those alone.
    pub held: bool,
}

impl Series {
    /// Series track `track` of run `run` in `store`: `None` for a track that is no series of samples.
    pub fn of(store: &Store, (run, track): (RunId, TrackId)) -> Option<Self> {
        let described = store.described(run).ok()?;
        let def = described.track_by_id(track)?;
        let (TrackKindOwned::Series(series), ItemsOwned::Numbers { element, .. }) = (&def.kind, &def.items) else {
            return None;
        };
        let clock = described.clocks.get(&def.clock.get());
        series.axes.is_empty().then(|| Self {
            label: def.label.clone(),
            channels: Count::new(series.channels.0),
            rate: clock.and_then(|clock| clock.ticks_per_second()?.checked_div(series.period)),
            element: *element,
            held: series.media.is_none(),
        })
    }

    /// [Self::of] a track whose samples are numbers the project holds, real or complex, of any width: what an analysis
    /// of levels reads. Bits are none.
    pub fn of_numbers(store: &Store, track: (RunId, TrackId)) -> Option<Self> {
        let numbers = |series: &Self| series.element.scalar() != Scalar::Bool && (1..=2).contains(&series.element.parts.0);
        Self::of(store, track).filter(|series| series.held && numbers(series))
    }

    /// Whether a sample is one real number, not a complex one of two.
    pub fn is_real(&self) -> bool {
        self.element.parts.0 == 1
    }
}
