//! Samples, a message each with a number for every channel.

use super::name::{identifier, unique};
use super::notes::Note;
use super::schema::{self, FieldDef, Holds};
use super::time::LogTimes;
use super::{ChannelDef, File, OWN};
use crate::wire::{Value, put};
use eventfull_export_module::api::{ChannelOwned, LossKind, LossOwned, Place, Ratio, Scale, ShapeOwned, Stored, ValuesOwned};
use eventfull_export_module::{Result, losses, unfit};
use std::collections::{BTreeMap, BTreeSet};

/// Most gaps that are told one by one.
const GAPS_MAX: usize = 4_096;

/// Samples being written.
#[derive(Debug)]
pub(super) struct Samples {
    channels: Vec<ChannelOwned>,
    names: Vec<String>,
    stored: Stored,
    rate: Ratio,
    /// The time of the first frame.
    first: Option<i64>,
    /// The number of the next frame.
    next: u64,
    /// The last frame of the last stretch that was not recorded.
    gap_end: Option<u64>,
    /// The first and the last frame of each such stretch.
    gaps: Vec<(u64, u64)>,
    more_gaps: u64,
    missing: u64,
    times: LogTimes,
    channel: u16,
}

impl Samples {
    pub(super) fn of(shape: &ShapeOwned, times: LogTimes) -> Result<Self> {
        let ShapeOwned::Samples { channels, stored, rate, first, .. } = shape else {
            return Err(unfit(Place::Track(0), "These are no samples."));
        };
        let mut taken = BTreeSet::new();
        Ok(Self {
            names: channels.iter().map(|channel| unique(identifier(&channel.name), &mut taken)).collect(),
            channels: channels.clone(),
            stored: *stored,
            rate: *rate,
            first: times.signed(*first),
            next: 0,
            gap_end: None,
            gaps: Vec::new(),
            more_gaps: 0,
            missing: 0,
            times,
            channel: 0,
        })
    }

    pub(super) fn losses(&self) -> Vec<LossOwned> {
        let place = Place::Track(0);
        let is_scaled = self.channels.iter().any(|channel| channel.scale.is_some());
        let is_wide = matches!(self.stored, Stored::I64 | Stored::U64);
        let wide = || LossOwned {
            place,
            kind: LossKind::Rounded,
            text: "Whole numbers beyond 2^53 are rounded to a double-precision number.".to_owned(),
        };
        is_scaled.then(|| losses::scaled_to_double(place)).into_iter().chain(is_wide.then(wide)).collect()
    }

    pub(super) fn begin(&mut self, file: &mut File) -> Result<()> {
        let fields: Vec<_> = (1..).zip(&self.names).map(|(number, name)| FieldDef::plain(name, number, Holds::Double)).collect();
        let topic = file.topic.clone();
        let schema = file.schema(&schema::own(&identifier(&topic), &fields, None))?;
        let mut metadata = BTreeMap::from([("frames_per_second".to_owned(), format!("{}/{}", self.rate.num, self.rate.den))]);
        for (channel, name) in self.channels.iter().zip(&self.names) {
            let own = if channel.name == *name { "" } else { &channel.name };
            for (what, text) in [
                ("unit", channel.unit.as_str()),
                ("name", own),
                ("description", &channel.description),
            ] {
                if !text.is_empty() {
                    metadata.insert(format!("{what}.{name}"), text.to_owned());
                }
            }
        }
        self.channel = file.channel(ChannelDef { topic: &topic, schema, metadata })?;
        Ok(())
    }

    /// When frame `number` is, from the zero of the file.
    fn time(&self, number: u64) -> Option<i64> {
        // spirit-level: allow(exact-units-in-bodies) a product of up to 128 bits, which no type with a unit holds
        let nanos = i128::from(number) * i128::from(self.rate.den) * 1_000_000_000;
        let rate = i128::from(self.rate.num.max(1));
        // to the nearest: no error adds up over the frames
        self.first?.checked_add(i64::try_from((nanos + rate / 2) / rate).ok()?)
    }

    /// Writes the next frame with `values`, the channels in order.
    fn frame(&mut self, values: impl Iterator<Item = f64>, file: &mut File) -> Result<()> {
        let mut data = Vec::new();
        for (number, value) in (1..).zip(values) {
            put(&mut data, number, Value::Fixed64(value.to_bits()));
        }
        let at = self.time(self.next);
        let at = self.times.whole(at);
        file.message(self.channel, at, &data)
    }

    pub(super) fn block(&mut self, (missing, values): (u64, &ValuesOwned), file: &mut File) -> Result<()> {
        if missing > 0 {
            self.gap(missing, file)?;
        }
        let channels = self.channels.len().max(1);
        let scales: Vec<Option<Scale>> = self.channels.iter().map(|channel| channel.scale).collect();
        for frame in 0..values.len() / channels {
            let numbers = scales.iter().enumerate().map(|(channel, scale)| {
                let stored = number(values, frame * channels + channel);
                scale.map_or(stored, |scale| scaled(stored, scale))
            });
            self.frame(numbers, file)?;
            self.next += 1;
        }
        Ok(())
    }

    /// Passes over `missing` frames. The first of them is a message of NaN, at which a viewer breaks the curve.
    fn gap(&mut self, missing: u64, file: &mut File) -> Result<()> {
        let last = self.next + missing - 1;
        self.missing += missing;
        // a long gap comes in several blocks
        let is_same = self.gap_end.is_some_and(|end| end + 1 == self.next);
        if !is_same {
            self.frame(core::iter::repeat_n(f64::NAN, self.names.len()), file)?;
        }
        let next = self.next;
        let same = self.gaps.last_mut().filter(|(_, end)| is_same && *end + 1 == next);
        if let Some((_, end)) = same {
            *end = last;
        } else if !is_same && self.gaps.len() < GAPS_MAX {
            self.gaps.push((next, last));
        } else if !is_same {
            self.more_gaps += 1;
        }
        self.gap_end = Some(last);
        self.next = last + 1;
        Ok(())
    }

    /// The gaps, and what only the samples showed.
    pub(super) fn end(&mut self) -> (Option<Note>, Vec<LossOwned>) {
        let mut losses = self.times.end();
        if self.missing == 0 {
            return (None, losses);
        }
        losses.push(LossOwned {
            place: Place::Track(0),
            kind: LossKind::Filled,
            text: format!("Frames that were not recorded are one message of NaN for each gap: {} frames.", self.missing),
        });
        let mut told = BTreeMap::from([("frames_not_recorded".to_owned(), self.missing.to_string())]);
        if self.more_gaps > 0 {
            told.insert("gaps_not_listed".to_owned(), self.more_gaps.to_string());
        }
        for (number, (first, last)) in (1_u32..).zip(&self.gaps) {
            // digits in front, so that a list by name is one by time
            for (what, frame) in [("from", *first), ("to", *last + 1)] {
                if let Some(at) = self.time(frame) {
                    told.insert(format!("{number:04}.{what}"), format!("{at} ns"));
                }
            }
        }
        (Some((format!("{OWN}gaps"), told)), losses)
    }
}

/// `stored` in the unit of its channel.
fn scaled(stored: f64, scale: Scale) -> f64 {
    let part = |num: i64, den: u64| num as f64 / den as f64;
    stored * part(scale.factor_num, scale.factor_den) + part(scale.offset_num, scale.offset_den)
}

/// The number at `place`; NaN for what is none.
// spirit-level: allow(exact-units-plain-number) a place in the interleaved samples of the export's contract
fn number(values: &ValuesOwned, place: usize) -> f64 {
    let number = match values {
        ValuesOwned::I64(all) => all.get(place).map(|value| *value as f64),
        ValuesOwned::U64(all) => all.get(place).map(|value| *value as f64),
        ValuesOwned::F64(all) => all.get(place).copied(),
        _ => exact(values, place),
    };
    number.unwrap_or(f64::NAN)
}

/// The number at `place` of a type whose every value a double holds; none for another type.
// spirit-level: allow(exact-units-plain-number) a place in the interleaved samples of the export's contract
fn exact(values: &ValuesOwned, place: usize) -> Option<f64> {
    fn at<T: Copy + Into<f64>>(all: &[T], place: usize) -> Option<f64> {
        all.get(place).map(|value| (*value).into())
    }
    match values {
        ValuesOwned::I8(all) => at(all, place),
        ValuesOwned::U8(all) => at(all, place),
        ValuesOwned::I16(all) => at(all, place),
        ValuesOwned::U16(all) => at(all, place),
        ValuesOwned::I32(all) => at(all, place),
        ValuesOwned::U32(all) => at(all, place),
        ValuesOwned::F32(all) => at(all, place),
        _ => None,
    }
}
