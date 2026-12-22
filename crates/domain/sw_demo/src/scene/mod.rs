//! The loop's scenes: each records into a store of its own, its run open until the scene ends so the timeline shows
//! it as it was written.

mod bits;
mod can;
mod pwm;
mod sound;

use crate::DemoError;
pub use bits::GPIO_LABEL;
pub(crate) use bits::{Bits, RECORDING as BITS_RECORDING, Word};
pub(crate) use can::{Bus, Can, filter_settings, heat_map_settings};
pub use can::{CAN_LABEL, FILTERS, HEAT_MAP_LABEL};
pub use pwm::PWM_LABELS;
pub(crate) use pwm::{Outputs, Pwm, RECORDING as PWM_RECORDING};
pub(crate) use sound::{RECORDING, Sound, Voice};
use sw_capture::eventfull_store::{SeriesWriter, StoreError};
use sw_capture::{Capture, CaptureError, Captures, RunId, SeriesTrack, Tick, TrackHints, TrackId};
use ww_si::Micros;

/// What the demo's store is told apart by, in place of a session's record id.
const RECORD: [u8; 16] = *b"scopewright-demo";

/// What tells the scene's run from other runs of its store.
const NONCE: u64 = 1;

/// A scene's tracks written from tick 0 of a run: the loop records them step by step, the demo project whole.
pub(crate) trait Writer: Sized {
    /// The ids of the tracks the scene adds.
    type Tracks;

    /// Adds the scene's tracks to `capture`, nothing written yet.
    fn add(capture: &mut Capture) -> Result<(Self::Tracks, Self), CaptureError>;

    /// Writes the whole scene, every track sealed.
    fn whole(self) -> Result<(), StoreError>;
}

/// Adds the series track `shape` to `capture` from its tick 0, its writer kept in what `keep` makes of it.
fn series<T>(capture: &mut Capture, shape: &SeriesTrack<'_>, keep: impl FnOnce(SeriesWriter) -> T) -> Result<(TrackId, T), CaptureError> {
    let (track, writer) = capture.add_series(shape, Tick(0), TrackHints::default())?;
    Ok((track, keep(writer)))
}

/// A lane of the scene shown: its track, and what it draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lane {
    /// The lane's track in the scene's store.
    pub track: TrackId,
    /// What the lane draws.
    pub kind: LaneKind,
}

/// What a lane of the scene draws, which sets its height.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum LaneKind {
    /// The word on 8 bit rows: scenes 1 and 2.
    Bits,
    /// A sound: scene 3.
    Sound,
    /// The sound's spectrogram as a heat map: scene 3.
    Spectrogram,
    /// A PWM output's bits: scene 4.
    Pwm,
    /// A PWM output's level through its filter: scene 4.
    Filtered,
    /// A CAN bus's frames: scene 5.
    Frames,
    /// The frames of a few identifiers, a filter's: scene 5.
    FilteredFrames,
    /// The frames per identifier as a heat map: scene 5.
    FramesPerId,
}

impl LaneKind {
    /// How the lane was made, in a few words and in a sentence, where its items do not tell.
    pub fn made(self) -> Option<(String, &'static str)> {
        match self {
            Self::Spectrogram => Some((
                format!("FFT {}", crate::synth::FFT),
                "The spectrogram of the sound above: each column is an FFT of that many samples.",
            )),
            Self::Filtered => Some(("low-pass filter".to_owned(), "The PWM output's level through a low-pass filter.")),
            Self::FilteredFrames => Some(("filter by ID".to_owned(), "The frames of the bus above whose identifier is in this range.")),
            Self::FramesPerId => Some((
                format!("{} IDs a row", crate::can::IDS_A_ROW),
                "How many frames of each few identifiers the bus carried, over time.",
            )),
            Self::Bits | Self::Sound | Self::Pwm | Self::Frames => None,
        }
    }
}

/// Two series the scene draws against each other in an XY view: scene 4's filtered outputs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XyPair {
    /// The run that holds both.
    pub run: RunId,
    /// The series across, its first channel.
    pub x: TrackId,
    /// The series up, its first channel.
    pub y: TrackId,
    /// The least x and y the whole path reaches, once drawn: what the view fits from the start.
    pub min: [f64; 2],
    /// The greatest x and y the whole path reaches.
    pub max: [f64; 2],
    /// Whether the path still grows.
    pub growing: bool,
}

/// The scene shown, and its store.
pub(crate) enum Scene {
    /// Bits and the deep zoom, scenes 1 and 2.
    Bits(Bits),
    /// Sound and its spectrogram, scene 3.
    Sound(Sound),
    /// PWM drawing the word in XY, scene 4.
    Pwm(Pwm),
    /// CAN frames through filters, then a heat map, scene 5.
    Can(Can),
}

impl Scene {
    /// The scene's store.
    pub(crate) fn captures(&self) -> &Captures {
        match self {
            Self::Bits(bits) => &bits.captures,
            Self::Sound(sound) => &sound.captures,
            Self::Pwm(pwm) => &pwm.captures,
            Self::Can(can) => &can.captures,
        }
    }

    /// The scene's lanes, top to bottom.
    pub(crate) fn lanes(&self) -> Vec<Lane> {
        match self {
            Self::Bits(bits) => vec![Lane { track: bits.track, kind: LaneKind::Bits }],
            Self::Sound(sound) => {
                let heat = sound.spectrogram().map(|track| Lane { track, kind: LaneKind::Spectrogram });
                [Lane { track: sound.track, kind: LaneKind::Sound }].into_iter().chain(heat).collect()
            }
            Self::Pwm(pwm) => {
                let kinds = [LaneKind::Pwm, LaneKind::Filtered, LaneKind::Pwm, LaneKind::Filtered];
                pwm.tracks.iter().zip(kinds).map(|(&track, kind)| Lane { track, kind }).collect()
            }
            Self::Can(can) => {
                let frames = Lane { track: can.track, kind: LaneKind::Frames };
                let under = match can.heat_map {
                    Some(track) => vec![Lane { track, kind: LaneKind::FramesPerId }],
                    None => can.filtered.iter().map(|&(_, track)| Lane { track, kind: LaneKind::FilteredFrames }).collect(),
                };
                [frames].into_iter().chain(under).collect()
            }
        }
    }

    /// How long the scene records from its tick 0: its tracks hold nothing past it.
    pub(crate) fn records_for(&self) -> Micros<u32> {
        match self {
            Self::Bits(_) => BITS_RECORDING,
            Self::Sound(_) => RECORDING,
            Self::Pwm(_) => PWM_RECORDING,
            Self::Can(_) => crate::can::RECORDING,
        }
    }

    /// Writes what the scene records up to `into` it.
    pub(crate) fn record(&mut self, into: Micros<u32>) -> Result<(), DemoError> {
        match self {
            Self::Bits(bits) => Ok(bits.record(into)?),
            Self::Sound(sound) => sound.record(into),
            Self::Pwm(pwm) => Ok(pwm.record(into)?),
            Self::Can(can) => can.record(into),
        }
    }
}
