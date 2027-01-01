//! The demo project (PLAT-60): every scene of the loop written whole into runs a caller begins, a tape each, for a
//! person to explore.
//!
//! [Take::write] writes a scene's tracks on a run from its tick 0, over [Take::span]. What the loop computes over a
//! scene the project leaves to the app's analyses: [can_filters] and [can_heat_map] give scene 5's settings, the
//! loop's own.

use crate::DemoError;
use crate::scene::{self, Bus, Outputs, Voice, Word, Writer};
use sw_capture::{Capture, Tick, TickSpan, TrackId};
use sw_producers::filter::FilterSettings;
use sw_producers::heat_map::HeatMapSettings;
use ww_si::Micros;

/// A scene of the demo project, each a tape of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// The word on 8 bit lanes, scene 1; scene 2 zooms into it.
    Bits,
    /// A sound whose spectrogram paints the word, scene 3.
    Sound,
    /// Two PWM outputs whose filtered levels draw the word in XY, scene 4.
    Pwm,
    /// CAN frames whose identifiers draw the word, scene 5.
    Can,
}

impl Take {
    /// Every scene, in the loop's order.
    pub const ALL: [Self; 4] = [Self::Bits, Self::Sound, Self::Pwm, Self::Can];

    /// The scene's name, which its tape and its run take.
    pub fn name(self) -> &'static str {
        match self {
            Self::Bits => "Bits",
            Self::Sound => "Sound",
            Self::Pwm => "PWM to XY",
            Self::Can => "CAN bus",
        }
    }

    /// The span of the run's own clock the scene covers, from its tick 0.
    pub fn span(self) -> TickSpan {
        let recording = match self {
            Self::Bits => scene::BITS_RECORDING,
            Self::Sound => scene::RECORDING,
            Self::Pwm => scene::PWM_RECORDING,
            Self::Can => crate::can::RECORDING,
        };
        TickSpan::new(Tick(0), end_of(recording)).expect("every scene lasts")
    }

    /// Writes the scene whole on `capture`'s run from its tick 0, every track sealed. Scene 5's frames read as frames
    /// only where the run's store carries their bundle ([sw_can::carrying_frames]).
    ///
    /// # Errors
    ///
    /// [DemoError::Capture] when a track cannot be added, [DemoError::Store] when the store refuses the samples.
    pub fn write(self, capture: &mut Capture) -> Result<Written, DemoError> {
        match self {
            Self::Bits => whole::<Word>(capture).map(Written::Bits),
            Self::Sound => whole::<Voice>(capture).map(Written::Sound),
            Self::Pwm => whole::<Outputs>(capture).map(Written::Pwm),
            Self::Can => whole::<Bus>(capture).map(Written::Frames),
        }
    }
}

/// The tracks a scene wrote, on the run it was written on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Written {
    /// Scene 1's word on 8 bit lanes.
    Bits(TrackId),
    /// Scene 3's sound.
    Sound(TrackId),
    /// Scene 4's tracks, in the order of [PWM_LABELS](crate::PWM_LABELS): each PWM, its filtered output under it.
    Pwm([TrackId; 4]),
    /// Scene 5's CAN frames.
    Frames(TrackId),
}

impl Written {
    /// The two filtered outputs scene 4 draws against each other, across and up; `None` for another scene.
    pub fn xy(self) -> Option<(TrackId, TrackId)> {
        match self {
            Self::Pwm([_, x, _, y]) => Some((x, y)),
            Self::Bits(_) | Self::Sound(_) | Self::Frames(_) => None,
        }
    }
}

/// The settings of scene 5's filter lanes over the frames, top to bottom.
pub fn can_filters() -> Vec<FilterSettings> {
    (0..scene::FILTERS).map(scene::filter_settings).collect()
}

/// The settings of scene 5's heat map of frames per identifier.
pub fn can_heat_map() -> HeatMapSettings {
    scene::heat_map_settings()
}

/// The tick `recording` ends at, from tick 0, a tick a nanosecond.
pub(crate) fn end_of(recording: Micros<u32>) -> Tick {
    Tick(i64::from(recording.get()) * 1_000)
}

/// Writes scene `W` whole on `capture`'s run: the tracks it added.
fn whole<W: Writer>(capture: &mut Capture) -> Result<W::Tracks, DemoError> {
    let (tracks, writer) = W::add(capture)?;
    writer.whole()?;
    Ok(tracks)
}
