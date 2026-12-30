//! An honest analysis as a program would hold it, for the tests of programs over tracks (DEC-7): it scales samples by a
//! setting and says in an item how many it read.
#![forbid(unsafe_code)]

use eventfull_pipeline::{Group, Info, Look, Outputs, Pipeline, Planning, Port, Result, Samples, Tracks, items, samples_of};
use eventfull_time::Tick;
use shrink_wrap::prelude::*;
use ww_si::Count;
use ww_si::units::Item;
use ww_tape::ElementDesc;
use ww_tape::samples::Scalar;

/// The id of [Scale] in its program.
pub const SCALE: &str = "scale";

/// The one input of every analysis of the test program.
pub const INPUT: Port = Port(0);
/// The output of samples of every analysis of the test program.
pub const SAMPLES: Port = Port(0);
/// The output of [Scale] that holds the [Total].
const TOTAL: Port = Port(1);

/// What was read, over the time it lies in.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Total {
    /// How many samples.
    pub samples: Count<Item, u32>,
}

items!(Total);

/// How the samples are scaled.
#[derive_shrink_wrap(owned, derive(Debug, Clone, Copy, PartialEq))]
pub struct ScaleSettings {
    /// What each sample is multiplied by.
    pub factor: f32,
}

impl Default for ScaleSettings {
    fn default() -> Self {
        Self { factor: 2.0 }
    }
}

impl Group for ScaleSettings {
    const ID: &'static str = "tech.vhrd.test-tracks.scale";
    const LABEL: &'static str = "Scale";
    const MODEL: &'static [u8] = ww_api::type_bundle!(crate::ScaleSettings);
}

/// The description of an analysis of the test program: it reads samples of 16 bits, one channel, and gives samples.
pub fn info(id: &str) -> Info {
    Info::new(id, &format!("Test {id}"), "For the tests.")
        .menu("Test")
        .takes_samples("samples", "Samples", samples_of(vec![ElementDesc::of_scalar(Scalar::I16, 1)], 1))
        .gives_samples("scaled", "Scaled")
}

/// Plans the samples of [info]: one for each that comes in.
///
/// # Errors
///
/// The input has no samples.
pub fn plan(tracks: &Tracks, plan: &mut Planning) -> Result<()> {
    plan.samples::<f32>(SAMPLES, 1, tracks.first(INPUT)?.period()?, None)
}

/// Scales samples.
pub struct Scale {
    factor: f32,
    /// The time of the first sample and after the last, once there is one
    read: Option<(Tick, Tick)>,
    count: Count<Item, u32>,
}

impl Pipeline for Scale {
    type Settings = ScaleSettings;

    fn info() -> Info {
        info(SCALE).gives::<Total>("total", "Total", Look::line("{samples} samples"))
    }

    fn plan(_settings: &ScaleSettings, tracks: &Tracks, plan: &mut Planning) -> Result<()> {
        self::plan(tracks, plan)
    }

    fn start(settings: ScaleSettings, _tracks: &Tracks) -> Result<Self> {
        Ok(Self { factor: settings.factor, read: None, count: Count::new(0) })
    }

    fn samples(&mut self, _from: Port, samples: Samples<'_>, out: &mut Outputs) -> Result<()> {
        let values = samples.values::<i16>()?;
        let (start, end) = (samples.tick(0)?, samples.tick(samples.len())?);
        let first = self.read.map_or(start, |(first, _)| first);
        self.read = Some((first, end));
        self.count = Count::new(self.count.get().saturating_add(u32::try_from(values.len()).unwrap_or(u32::MAX)));
        let scaled: Vec<f32> = values.iter().map(|value| f32::from(*value) * self.factor).collect();
        out.samples(SAMPLES, start, &scaled)?;
        // the item is still to come, and begins where the samples do
        out.hold(TOTAL, first)
    }

    fn finish(self, out: &mut Outputs) -> Result<()> {
        match self.read {
            Some((first, end)) => out.put(TOTAL, first..end, &Total { samples: self.count }),
            None => Ok(()),
        }
    }
}
