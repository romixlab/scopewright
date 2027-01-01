//! How far off the values of a series may be, as a column beside them (TL-387): the deviations the app kept with the means
//! it computed. A series without them has no such column.

use super::{Layout, Piece, Read, Run, not_laid};
use crate::OpenError;
use crate::about::text;
use core::ops::Range;
use eventfull_export_host::SourceError;
use eventfull_export_host::api::{ChannelOwned, FactOwned, Stored, ValuesOwned};
use sw_api_types::{RunId, TrackId};
use sw_capture::Captures;
use sw_reader::{SampleReader, spreads, unit_of};
use ww_tape::samples::Scalar;

/// The name of the column, and of the fact where there is none.
pub(super) const UNCERTAINTY: &str = "Uncertainty";
/// What the column holds.
const ABOUT: &str = "One standard deviation of the samples each value is the mean of, both ways. NaN for a value nobody knows it of.";
/// What a file of blocks says instead.
const LEFT_OUT: &str = "left out: this format takes the recorded blocks alone. CSV, Arrow and NumPy have a column for it.";

/// The deviations of the means that `track` holds in run `id`; `None` for a track without them.
pub(super) fn deviations(captures: &Captures, id: RunId, track: TrackId) -> Result<Option<SampleReader>, OpenError> {
    let described = captures.store().described(id).map_err(OpenError::Store)?;
    let beside = spreads(&described).get(&track).copied();
    beside.map(|beside| SampleReader::open(captures.store(), id, beside).map_err(not_laid)).transpose()
}

impl Layout {
    /// Whether the column is there: the values are doubles of one channel, as all means are.
    fn has_uncertainty(&self) -> bool {
        let is_one = self.channels.len() == 1 && self.parts() == 1;
        let is_plain = self.scaling.stored == Stored::F64 && self.scaling.scale.is_none();
        is_one && is_plain && self.runs.iter().any(|run| run.deviations.is_some())
    }

    /// The column of the contract; `None` where it is not there.
    pub(super) fn uncertainty(&self) -> Option<ChannelOwned> {
        let run = self.runs.first().filter(|_| self.has_uncertainty())?;
        Some(ChannelOwned {
            name: UNCERTAINTY.to_owned(),
            unit: unit_of(run.samples.def()),
            description: ABOUT.to_owned(),
            scale: None,
        })
    }

    /// That a file of blocks lacks the column, where there would be one.
    pub(super) fn left_out(&self) -> Option<FactOwned> {
        self.has_uncertainty().then(|| text(UNCERTAINTY, LEFT_OUT))
    }

    /// How many values of one frame go out.
    pub(super) fn width(&self) -> usize {
        self.lanes().len() + usize::from(self.has_uncertainty())
    }

    /// `values`, the samples `range` of `piece`, each with its uncertainty behind it where the column is there.
    pub(super) fn beside(&self, piece: &Piece, range: Range<u64>, values: ValuesOwned) -> Result<ValuesOwned, SourceError> {
        let ValuesOwned::F64(values) = values else { return Ok(values) };
        if !self.has_uncertainty() {
            return Ok(ValuesOwned::F64(values));
        }
        let run = self.runs.get(piece.run).ok_or("a piece of a run that is not held")?;
        let deviations = of_run(run, range, values.len())?;
        if deviations.len() != values.len() {
            return Err("the deviations of a series do not lie beside its values".into());
        }
        Ok(ValuesOwned::F64(values.into_iter().zip(deviations).flat_map(<[f64; 2]>::from).collect()))
    }
}

/// The deviations of the samples `range` of `run`, of which there are `count`; NaN for a run without them.
// spirit-level: allow(exact-units-plain-number) the length of a Vec the caller holds
fn of_run(run: &Run, range: Range<u64>, count: usize) -> Result<Vec<f64>, SourceError> {
    let Some(samples) = &run.deviations else {
        return Ok(vec![f64::NAN; count]);
    };
    if samples.scalar() != Scalar::F64 {
        return Err("the deviations of a series are no doubles".into());
    }
    Read { samples, range, lanes: &[0] }.read()
}
