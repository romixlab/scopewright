//! The sound of a film of the screen: what the playhead passed, read again from the recorded data.

use eventfull_export_video::{SOUND_CHANNELS, SOUND_RATE};
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{SessionTime, TrackId};
use sw_picture_api::video::{ClipSpan, Speed};
use ww_si::units::Sample;
use ww_si::{Count, Nanos};

/// What of a project is heard.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Sounds {
    /// Nothing: playback stands, or no sound plays.
    #[default]
    Nothing,
    /// This lane alone.
    Lane(TrackId),
    /// Every sound track together, as the timeline plays them, but these.
    AllBut(Arc<BTreeSet<TrackId>>),
}

/// What is heard from a moment of the film on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Heard {
    /// The moment.
    pub from: ClipSpan,
    /// Where the playhead stood.
    pub playhead: SessionTime,
    /// How it moved: only [Speed::RECORDED] is heard.
    pub speed: Speed,
    /// What sounds.
    pub sounds: Sounds,
}

/// Why a stretch of sound is not there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SoundLost {
    /// The lane is gone or cannot be read.
    Unread(String),
}

impl core::fmt::Display for SoundLost {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Unread(why) => write!(f, "the lane's sound was not read: {why}"),
        }
    }
}

impl core::error::Error for SoundLost {}

/// The lanes of a project as sound.
pub trait LaneSounds: Send {
    /// The next `count` samples of each channel of `lane` from `from` on: 48 kHz, left and right by turns, silence in a gap.
    ///
    /// # Errors
    ///
    /// [SoundLost] when the lane cannot be read.
    fn samples(&mut self, lane: TrackId, from: SessionTime, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundLost>;

    /// The next `count` samples of each channel of every sound track together but those `left_out`, as [Self::samples]
    /// gives those of one lane: added up, and turned down softly where the sum goes past full scale.
    ///
    /// # Errors
    ///
    /// [SoundLost] when the project cannot be read; one track that cannot be read is silent.
    fn mixed(&mut self, left_out: &BTreeSet<TrackId>, from: SessionTime, count: Count<Sample, u32>) -> Result<Vec<f32>, SoundLost>;
}

/// The sound of a film between two of its moments, after `notes`: 48 kHz, left and right by turns.
///
/// The notes are in the order of their moments. Each counts up to the next, also one before the first moment; what
/// it names is heard from its playhead on, fading in at its start and out at its end, and elsewhere there is silence. The answer
/// holds exactly the samples between the two moments, so calls for one stretch after another miss none and repeat none.
/// It fades out only before a note it is given, so `notes` reach past the second moment where they can.
///
/// # Errors
///
/// [SoundLost] when a lane cannot be read.
pub fn heard(notes: &[Heard], span: [ClipSpan; 2], lanes: &mut dyn LaneSounds) -> Result<Vec<f32>, SoundLost> {
    let [first, last] = span.map(sample_at);
    let mut sound = vec![0.0; values(last.saturating_sub(first))?];
    let nexts = notes.iter().skip(1).map(|next| Some(sample_at(next.from))).chain([None]);
    for (note, next) in notes.iter().zip(nexts) {
        if note.speed != Speed::RECORDED || note.sounds == Sounds::Nothing {
            continue;
        }
        let stretch = Stretch { note, begins: sample_at(note.from), ends: next };
        let (from, to) = (stretch.begins.max(first), next.map_or(last, |next| next.min(last)));
        if from >= to {
            continue;
        }
        let place = values(from - first)?..values(to - first)?;
        if let Some(room) = sound.get_mut(place) {
            stretch.read(from, room, lanes)?;
        }
    }
    Ok(sound)
}

/// How long a stretch fades in at its start and out at its end: 2 ms.
const FADE: Count<Sample, u16> = Count::new(96);

/// Most samples a lane is asked for at once: 10 s.
const ASKED_MAX: Count<Sample, u32> = Count::new(480_000);

/// The channels of the film's sound.
const CHANNELS: usize = SOUND_CHANNELS as usize;

/// A second of a film.
const SECOND: ClipSpan = ClipSpan::new(1_000_000_000);

/// The sample at `moment` of the film, rounded down.
fn sample_at(moment: ClipSpan) -> u64 {
    // 48 000 samples a second of 10^9 ns: fewer samples than nanoseconds, so it fits
    (u128::from(moment.get()) * u128::from(SOUND_RATE) / u128::from(SECOND.get())) as u64
}

/// The values that `each` samples of each channel take.
fn values(each: u64) -> Result<usize, SoundLost> {
    let values = usize::try_from(each).ok().and_then(|each| each.checked_mul(CHANNELS));
    values.ok_or_else(|| SoundLost::Unread("more sound was asked for at once than memory holds".to_owned()))
}

/// The film's samples over which one note is heard.
struct Stretch<'a> {
    note: &'a Heard,
    /// Its first sample, counted from the film's start.
    begins: u64,
    /// Just after its last; `None` while no note ends it.
    ends: Option<u64>,
}

impl Stretch<'_> {
    /// Fills `room` with the note's sound from the film's sample `from` on; what the project does not give stays silent.
    fn read(&self, from: u64, room: &mut [f32], lanes: &mut dyn LaneSounds) -> Result<(), SoundLost> {
        let mut at = from;
        for piece in room.chunks_mut(ASKED_MAX.get() as usize * CHANNELS) {
            // no more than ASKED_MAX
            let asked = (piece.len() / CHANNELS) as u32;
            let Some(playhead) = self.playhead_at(at) else {
                return Ok(());
            };
            let count = Count::new(asked);
            let given = match &self.note.sounds {
                Sounds::Nothing => return Ok(()),
                Sounds::Lane(lane) => lanes.samples(*lane, playhead, count)?,
                Sounds::AllBut(left_out) => lanes.mixed(left_out, playhead, count)?,
            };
            for (sample, (heard, given)) in (at..).zip(piece.chunks_exact_mut(CHANNELS).zip(given.chunks_exact(CHANNELS))) {
                let gain = self.gain(sample);
                for (heard, given) in heard.iter_mut().zip(given) {
                    *heard = given * gain;
                }
            }
            at += u64::from(asked);
        }
        Ok(())
    }

    /// Where the playhead stood at the film's `sample`, from the note alone; `None` past what a session time holds.
    fn playhead_at(&self, sample: u64) -> Option<SessionTime> {
        let film = i128::from(sample) * i128::from(SECOND.get()) / i128::from(SOUND_RATE);
        let passed = film - i128::from(self.note.from.get());
        let at = i64::try_from(i128::from(self.note.playhead.raw()) + passed).ok()?;
        Some(SessionTime::new(Nanos::new(at)))
    }

    /// How loud `sample` is, 0 to 1: it rises from the stretch's first sample and falls to its last.
    fn gain(&self, sample: u64) -> f32 {
        let since = sample.saturating_sub(self.begins);
        let left = self.ends.map_or(u64::MAX, |ends| ends.saturating_sub(sample).saturating_sub(1));
        // at most FADE, so it fits
        let step = since.min(left).min(u64::from(FADE.get())) as u16;
        f32::from(step) / f32::from(FADE.get())
    }
}
