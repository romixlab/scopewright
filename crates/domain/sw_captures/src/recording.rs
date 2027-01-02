//! What a file holds, as the app is told before its samples are read.

use crate::curve::Curve;
use crate::lane::Lane;
use crate::told::Told;
use eventfull_reader_module::api::{FoundClockOwned, FoundOwned, RecordingOwned};
use eventfull_reader_module::tables::name;
use eventfull_reader_module::{BundleOwned, Result as ReadResult};
use std::collections::BTreeSet;
use sw_capture::Tick;
use sw_items::definitions::{SOURCE_API_HASH, SOURCE_BUNDLE};
use sw_items::logic::LOGIC_MARK_LABEL;
use ww_si::exact_units::Ratio64;
use ww_si::units::Sample;
use ww_si::{Count, Index};
use ww_tape::{ClockNum, TrackNum};

/// The clock of the file, which counts nanoseconds from its start.
pub(crate) const CLOCK: ClockNum = ClockNum::new(1);
/// The number of the first curve, behind the lane and its marks.
const CURVES: u32 = 3;

/// The channels of a file.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Channels {
    /// The digital ones.
    pub lane: Option<Lane>,
    /// The analog ones.
    pub curves: Vec<Curve>,
}

impl Channels {
    /// Adds an analog channel called `name`; one of the same name gets a number behind it.
    pub(crate) fn curve(&mut self, name: &str, period: Ratio64, samples: Count<Sample, u64>) {
        let mut taken: BTreeSet<String> = self.curves.iter().map(|curve| curve.name.clone()).collect();
        taken.insert(LOGIC_MARK_LABEL.to_owned());
        taken.extend(self.lane.as_ref().map(Lane::label));
        let mut own = name.to_owned();
        let mut again = 2;
        while taken.contains(&own) {
            own = format!("{name} ({again})");
            again += 1;
        }
        let number = TrackNum::new(CURVES + self.curves.len() as u32);
        self.curves.push(Curve { number, name: own, period, samples });
    }

    /// What the file `file_name` holds, with what `told` says of it.
    ///
    /// # Errors
    ///
    /// The digital channels are none or too many.
    pub(crate) fn found(&self, file_name: &str, mut told: Told) -> ReadResult<FoundOwned> {
        let file_name = name(file_name);
        let mut tracks = Vec::new();
        if let Some(lane) = &self.lane {
            tracks.extend(lane.tracks(&file_name)?);
            lane.told().into_iter().for_each(|text| told.note(text));
        }
        tracks.extend(self.curves.iter().map(|curve| curve.track(&file_name)));
        let (notes, left_out) = told.sentences();
        let recording = RecordingOwned {
            name: file_name,
            conditions: self.lane.as_ref().map(Lane::conditions).unwrap_or_default(),
            start: None,
            about: None,
            clocks: vec![FoundClockOwned { number: CLOCK, clock: sw_pcap::clock() }],
            // it defines the marks and the unit of the curves
            bundles: vec![BundleOwned { hash: SOURCE_API_HASH.to_vec(), bytes: SOURCE_BUNDLE.to_vec() }],
            tracks,
        };
        Ok(FoundOwned {
            recordings: vec![recording],
            notes,
            left_out,
            ..FoundOwned::default()
        })
    }
}

/// The time of sample `sample` of samples that begin at `start`; the end of the timeline where it is past it.
pub(crate) fn tick(start: Tick, period: Ratio64, sample: Index<Sample, u64>) -> Tick {
    let (num, den) = period.parts();
    let after = u128::from(sample.get()) * u128::from(num) / u128::from(den.max(1));
    Tick(i64::try_from(after).map_or(i64::MAX, |after| start.0.saturating_add(after)))
}

/// Whether `samples` samples that begin at `start` end before the timeline does.
pub(crate) fn fits(start: Tick, period: Ratio64, samples: Count<Sample, u64>) -> bool {
    tick(start, period, Index::new(samples.get())).0 < i64::MAX
}
