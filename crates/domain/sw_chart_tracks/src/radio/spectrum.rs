//! The spectrum of a signal, against its mask where one is set.

use crate::figure::Figure;
use crate::progress::Progress;
use crate::protocol::{Place, noted};
use crate::radio::RadioSettings;
use crate::radio::source::Lanes;
use crate::radio::spectra::{Frames, hertz, level, unit};
use crate::{ChartKind, NoChart};
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use ve_chart::{Axis, Chart, Column, DecibelOf, Layer, Look, Mark, Pane, Scale, Series, Xy};
use ve_chart_kinds::radio::{MaskError, MaskReading, SpectralMask, Verdict, Worst};

/// Points of a transform where none are set.
const POINTS: u32 = 4_096;
/// Over how many steps of a spectrum a steady tone spreads.
const TONE: usize = 3;
/// Parts over the mask in the values read at most.
const OVER_MAX: usize = 50;

/// The spectrum of all of `lanes`.
pub(crate) fn draw(lanes: &Lanes, settings: &RadioSettings, ((run, _), progress): (Place, &Progress)) -> Result<Figure, NoChart> {
    let kind = ChartKind::SpectralMask;
    let mut frames = Frames::new(lanes, settings, (kind, POINTS))?;
    let (mean, count, lost) = mean(lanes, &mut frames, progress)?;
    let [start, step] = frames.frequency;
    let wide = settings.bandwidth.map_or(1, |bandwidth| (bandwidth / step).round() as usize | 1);
    if wide > mean.len() {
        return Err(NoChart::Lacks(kind, "The bandwidth is wider than the whole spectrum of this lane."));
    }
    let levels = banded(&mean, wide);
    let frequency: Vec<f64> = (0..levels.len()).map(|n| start + step * n as f64).collect();
    let (unit, zero) = unit(&lanes.held().symbol());

    let bandwidth = step * wide as f64;
    let mut notes = lanes.notes();
    notes.push(format!(
        "Each level is the power within {}, the mean of {count} frames of {} samples.",
        hertz(bandwidth),
        frames.points()
    ));
    if wide < TONE {
        notes.push(format!(
            "A steady tone spreads over about {TONE} steps of {}: a wider bandwidth reads its whole power.",
            hertz(step)
        ));
    }
    notes.push(zero);
    if lost > 0 {
        notes.push(format!("{lost} frames with lost samples are left out."));
    }
    let highest = frequency.iter().zip(&levels).filter(|(_, level)| level.is_finite());
    let highest = highest
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(at, level)| json!({ "frequency_hz": at, "level": level }));
    let (chart, mask) = against(settings, (frequency, levels), &unit, &mut notes)?;
    let read = json!({
        "unit": unit,
        "bandwidth_hz": bandwidth,
        "step_hz": step,
        "frames": count,
        "highest": highest,
        "mask": mask,
    });
    Ok(Figure {
        chart: noted(chart, notes),
        run: Some(run),
        // across is frequency
        origin: None,
        read,
        leads: HashMap::new(),
        moments: HashMap::new(),
        rows: None,
        sweep: None,
        is_of_samples: true,
    })
}

/// The mean power of the whole frames of `lanes` at each frequency, how many they are, and how many have lost samples.
fn mean(lanes: &Lanes, frames: &mut Frames, progress: &Progress) -> Result<(Vec<f64>, usize, usize), NoChart> {
    let mut sums = vec![0.0; frames.columns()];
    let (mut count, mut lost) = (0_usize, 0);
    for stretch in lanes.stretches() {
        lost += frames.each(stretch, progress, |_, power| {
            count += 1;
            sums.iter_mut().zip(power).for_each(|(sum, power)| *sum += f64::from(*power));
        })?;
    }
    if count == 0 {
        return Err(NoChart::Empty);
    }
    sums.iter_mut().for_each(|sum| *sum /= count as f64);
    Ok((sums, count, lost))
}

/// The spectrum in `unit` against the mask of `settings`, and what the mask tells; alone where none is set.
fn against(
    settings: &RadioSettings,
    (frequency, levels): (Vec<f64>, Vec<f64>),
    unit: &str,
    notes: &mut Vec<String>,
) -> Result<(Chart, Json), MaskError> {
    if settings.mask.is_empty() {
        notes.push("No mask is set: add its points in Settings.".to_owned());
        return Ok((plain((frequency, levels), unit)?, Json::Null));
    }
    let mut mask = SpectralMask::new(frequency, levels, unit, settings.mask.clone())
        .about(settings.center)
        .from_level(settings.reference.level());
    if settings.mirrored {
        mask = mask.mirrored();
    }
    let (chart, got) = mask.draw()?;
    if got.verdict == Verdict::NotAllMeasured {
        notes.push("The mask reaches past the spectrum: not all of it was measured.".to_owned());
    }
    Ok((chart, mask_json(&got)))
}

/// The level of the power within `wide` steps about each frequency, an odd number; NaN where they are not all there.
fn banded(power: &[f64], wide: usize) -> Vec<f64> {
    let half = wide / 2;
    let mut levels = vec![f64::NAN; power.len()];
    // the power up to each step: a band is the difference of two, right to 150 dB under the whole power
    let mut upto = Vec::with_capacity(power.len() + 1);
    upto.push(0.0);
    upto.extend(power.iter().scan(0.0, |sum, power| {
        *sum += power;
        Some(*sum)
    }));
    let bands = power.windows(wide).zip(upto.iter().zip(upto.iter().skip(wide)));
    for (level_at, (band, (from, to))) in levels.iter_mut().skip(half).zip(bands) {
        *level_at = level(if wide == 1 { band[0] } else { to - from });
    }
    levels
}

/// A spectrum alone.
fn plain((frequency, levels): (Vec<f64>, Vec<f64>), unit: &str) -> Result<Chart, ve_chart::DataError> {
    let line = Series::new(Column::from(frequency), Column::from(levels))?;
    let layer = Layer::new("spectrum", Mark::Line(line), Look::series(0).unnamed());
    let y = Axis::new("Level", unit).scale(Scale::Decibel(DecibelOf::Level));
    Ok(Chart::new([Pane::new(Xy::new(Axis::new("Frequency", "Hz"), y), [layer])]))
}

/// What the mask tells.
fn mask_json(got: &MaskReading) -> Json {
    let worst =
        |worst: &Worst| json!({ "frequency_hz": worst.frequency, "level": worst.level, "limit": worst.limit, "margin_db": worst.margin });
    let over = got
        .over
        .iter()
        .take(OVER_MAX)
        .map(|over| json!({ "span_hz": over.span, "worst": worst(&over.worst) }));
    json!({
        "verdict": match got.verdict {
            Verdict::Passes => "passes",
            Verdict::Fails => "fails",
            Verdict::NotAllMeasured => "not all measured",
        },
        "least_margin": worst(&got.worst),
        "parts_over": got.over.len(),
        "first_over": over.collect::<Vec<_>>(),
        "reference": got.reference,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_band_holds_the_power_of_its_steps_and_its_ends_have_none() {
        let levels = banded(&[1.0, 1.0, 98.0, 1.0, 0.0], 3);
        assert!(levels[0].is_nan() && levels[4].is_nan());
        assert!((levels[1] - 20.0).abs() < 1e-9 && (levels[2] - 20.0).abs() < 1e-9, "{levels:?}");
        assert_eq!(banded(&[1.0, 10.0], 1), [0.0, 10.0]);
    }
}
