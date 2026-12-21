//! The bars of a level meter between two readings: they follow the measured levels as a meter's do.
//!
//! A peak shows at once and falls at a steady rate, the rms glides, the held peak stays as long as the card holds it
//! and then falls. [`Bars::advance`] moves them by the time that passed, so they move alike at any frame rate.

use eventfull_audio_in::{ChannelLevel, Level, LevelsOwned};
use std::time::Duration;

/// The level at the foot of a bar, in dBFS: what is quieter shows as an empty bar.
// spirit-level: allow(exact-units-plain-number) a constant Level cannot be made: its constructor checks a float
pub const FLOOR: f32 = -90.0;

/// How fast a peak falls, in dB a second: from full scale to the foot of the bar in under four seconds.
// spirit-level: allow(exact-units-plain-number) a rate of a logarithmic unit, used in one product
const FALL: f32 = 24.0;

/// The time in which the rms covers 63 % of its way to the measured one.
const GLIDE: Duration = Duration::from_millis(80);

/// How close a bar comes to its level before it rests there, in dB: far less than a pixel of a bar.
// spirit-level: allow(exact-units-plain-number) a difference of two levels, compared once
const REST: f32 = 0.05;

/// One channel's bar as drawn, no level below [`FLOOR`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bar {
    /// The root mean square, gliding to the measured one.
    pub rms: Level,
    /// The peak, falling from the last loud one.
    pub peak: Level,
    /// The highest peak of the hold, falling after it.
    pub held: Level,
}

impl Bar {
    /// The bar at the levels measured on `channel`.
    pub fn at(channel: &ChannelLevel) -> Self {
        Self {
            rms: floored(channel.rms),
            peak: floored(channel.peak),
            held: floored(channel.held),
        }
    }

    /// Moves toward `to` by `passed`.
    fn advance(&mut self, to: &Self, passed: Duration) {
        self.peak = fallen(self.peak, to.peak, passed);
        self.held = fallen(self.held, to.held, passed);
        self.rms = glided(self.rms, to.rms, passed);
    }
}

/// The bars of a card's channels, in the stream's order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bars {
    channels: Vec<Bar>,
}

impl Bars {
    /// The bars, one per channel.
    pub fn channels(&self) -> &[Bar] {
        &self.channels
    }

    /// Moves the bars toward `levels` by the time that `passed`; whether they still move. Bars of another number of
    /// channels, or none yet, start at the levels.
    pub fn advance(&mut self, levels: &LevelsOwned, passed: Duration) -> bool {
        let to: Vec<Bar> = levels.channels.iter().map(Bar::at).collect();
        if self.channels.len() == to.len() {
            for (bar, to) in self.channels.iter_mut().zip(&to) {
                bar.advance(to, passed);
            }
        } else {
            self.channels.clone_from(&to);
        }
        self.channels != to
    }
}

/// `level`, or [`FLOOR`] for a quieter one.
fn floored(level: Level) -> Level {
    level_of(level.get().max(FLOOR), level)
}

/// A peak at `from` after `passed`: at `to` when that is higher, else fallen toward it.
fn fallen(from: Level, to: Level, passed: Duration) -> Level {
    level_of((from.get() - FALL * passed.as_secs_f32()).max(to.get()), to)
}

/// An rms at `from` after `passed`, on its way to `to`.
fn glided(from: Level, to: Level, passed: Duration) -> Level {
    let left = (from.get() - to.get()) * (-passed.as_secs_f32() / GLIDE.as_secs_f32()).exp();
    if left.abs() < REST { to } else { level_of(to.get() + left, to) }
}

/// `value` as a level; `measured`, the level it was computed for, where it is no number.
fn level_of(value: f32, measured: Level) -> Level {
    Level::try_new(value).unwrap_or(measured)
}
