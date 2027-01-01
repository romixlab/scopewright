//! The power of a signal over frequency, frame by frame.

use crate::progress::Progress;
use crate::radio::source::{Lanes, Stretch};
use crate::{ChartKind, NoChart, POINTS, RadioSettings};
use eventfull_dsp::{Complex, ShortTime, Window};

/// The power that stands for none: silence has a level too.
const POWER_MIN: f64 = 1e-20;

/// The transform of frames of one size, each sharing half of its samples with the next.
pub(crate) struct Frames {
    analysis: ShortTime,
    is_complex: bool,
    /// From one frame to the next, in seconds.
    pub(crate) hop: f64, // spirit-level: allow(C0033) seconds, in the plain numbers of a chart's columns
    /// The frequency of the first column and the step to the next, in hertz.
    pub(crate) frequency: [f64; 2],
    frame: Vec<Complex>,
    power: Vec<f32>,
}

impl Frames {
    /// Frames for a chart of `kind` of `lanes`, of the points set or else of so many `usual` ones, fewer where no stretch
    /// is that long.
    pub(crate) fn new(lanes: &Lanes, settings: &RadioSettings, (kind, usual): (ChartKind, u32)) -> Result<Self, NoChart> {
        let longest = lanes.stretches().map(|stretch| stretch.real.len()).max().ok_or(NoChart::Empty)?;
        if longest < POINTS[0] as usize {
            return Err(NoChart::Lacks(kind, "There are fewer than 16 samples in a row: too few for a spectrum."));
        }
        let wanted = settings.points.unwrap_or(usual) as usize;
        let points = wanted.min(1 << longest.ilog2());
        let is_complex = lanes.is_complex();
        let step = lanes.held().step();
        let bin = 1.0 / (points as f64 * step);
        let first = if is_complex { -(points as f64) / 2.0 * bin } else { 0.0 };
        let analysis = ShortTime::new(points, Window::Hann);
        let columns = if is_complex { points } else { analysis.real_bins() };
        Ok(Self {
            is_complex,
            hop: (points / 2) as f64 * step,
            frequency: [first, bin],
            frame: vec![Complex::default(); points],
            power: vec![0.0; columns],
            analysis,
        })
    }

    /// How many frequencies a frame has.
    pub(crate) const fn columns(&self) -> usize {
        self.power.len()
    }

    /// How many samples a frame has.
    pub(crate) fn points(&self) -> usize {
        self.analysis.len()
    }

    /// Gives `take` the number of each frame of `stretch` and its power per frequency. How many frames were left out for
    /// the samples they lack.
    pub(crate) fn each(
        &mut self,
        stretch: Stretch<'_>,
        progress: &Progress,
        mut take: impl FnMut(usize, &[f32]),
    ) -> Result<usize, NoChart> {
        let points = self.points();
        let mut lost = 0;
        for (n, at) in (0..stretch.real.len()).step_by(points / 2).enumerate() {
            let Some(real) = stretch.real.get(at..at + points) else { break };
            if progress.is_stopped() {
                return Err(NoChart::Stopped);
            }
            sw_compute::give_way();
            let imaginary = stretch.imaginary.and_then(|all| all.get(at..at + points));
            let is_whole = real.iter().chain(imaginary.unwrap_or_default()).all(|value| value.is_finite());
            if !is_whole {
                lost += 1;
                continue;
            }
            match imaginary.filter(|_| self.is_complex) {
                Some(imaginary) => {
                    for ((into, re), im) in self.frame.iter_mut().zip(real).zip(imaginary) {
                        *into = Complex { re: *re, im: *im };
                    }
                    self.analysis.power_complex(&self.frame, &mut self.power);
                }
                None => self.analysis.power_real(real, &mut self.power),
            }
            take(n, &self.power);
        }
        Ok(lost)
    }
}

/// The level of the mean square `power`, in decibels.
pub(crate) fn level(power: f64) -> f64 {
    10.0 * libm::log10(power.max(POWER_MIN))
}

/// The unit of levels of samples in the unit `symbol`, and what 0 of it is.
pub(crate) fn unit(symbol: &str) -> (String, String) {
    if symbol.is_empty() {
        let note = "0 dB is a mean square of 1: a sine from -1 to 1 has -3 dB.";
        return ("dB".to_owned(), note.to_owned());
    }
    (format!("dB{symbol}"), format!("0 dB{symbol} is 1 {symbol} rms."))
}

/// `frequency` with as many digits as a sentence needs.
pub(crate) fn hertz(frequency: f64) -> String {
    let rounded = format!("{frequency:.3e}").parse().unwrap_or(frequency);
    ve_chart::Unit::new("Hz").text(rounded)
}
