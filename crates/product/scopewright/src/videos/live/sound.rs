//! The sound of a film while it is made: what the playhead passed, and the person's voice, a second after another.

use eventfull_export_video::{SOUND_CHANNELS, SOUND_RATE, Sound, Sounds};
use std::sync::Arc;
use sw_api::sw_picture_api::video::{ClipSound, ClipSpan};
use sw_commands::{Commands, FilmWanted};
use sw_devices::VoiceSource;
use sw_video::{Film, FilmError, Heard, LaneSounds, Voice, heard};
use ww_si::{Count, Nanos, Percent};

use super::notes::Part;
use crate::videos::VoiceNow;

/// How far the data's sound stays behind the film: a playhead that jumped is told a pass later, and a take that records
/// grows in steps.
const BEHIND: Nanos<u64> = Nanos::new(1_000_000_000);

/// The longest stretch read at once.
const STRETCH_MAX: Nanos<u64> = Nanos::new(1_000_000_000);

/// The sounds of a film.
pub(super) struct Sounding {
    lanes: Option<Box<dyn LaneSounds>>,
    /// Whether the data's sound is on the film.
    has_data: bool,
    mic: Option<Mic>,
    /// How far each sound is written.
    data_to: ClipSpan,
    voice_to: ClipSpan,
}

/// The microphone the person picked.
struct Mic {
    commands: Commands,
    key: String,
    source: Option<Arc<dyn VoiceSource>>,
    voice: Option<Voice>,
    is_muted: bool,
    is_gone: bool,
}

/// How far the film is, for its sound.
pub(super) struct Until<'a> {
    pub(super) film: ClipSpan,
    /// Whether the film ends there: nothing waits then.
    pub(super) is_end: bool,
    /// The entries of the playhead.
    pub(super) heard: &'a [Heard],
    /// The parts without a break from [Sounding::written] to `film`.
    pub(super) parts: &'a [Part],
}

impl Sounding {
    /// The sounds of the film `wanted`, whose microphone is open from now on.
    pub(super) fn open(commands: &Commands, wanted: &FilmWanted) -> Self {
        let own = commands.of_project(wanted.connection, wanted.project);
        let lanes = own.as_ref().map(Commands::lane_sounds);
        let mic = wanted.voice.as_ref().map(|key| {
            let mut mic = Mic {
                commands: own.unwrap_or_else(|| commands.clone()),
                key: key.clone(),
                source: commands.voices(),
                voice: None,
                is_muted: false,
                is_gone: false,
            };
            mic.open();
            mic
        });
        Self {
            lanes,
            has_data: wanted.how.sound,
            mic,
            data_to: ClipSpan::new(0),
            voice_to: ClipSpan::new(0),
        }
    }

    /// The sounds of the file, and its tracks in their order.
    pub(super) fn tracks(&self) -> (Sounds, Vec<ClipSound>) {
        match (self.has_data, self.mic.is_some()) {
            (false, false) => (Sounds::None, Vec::new()),
            (true, false) => (Sounds::One(Sound::Data), vec![ClipSound::Data]),
            (false, true) => (Sounds::One(Sound::Voice), vec![ClipSound::Voice]),
            (true, true) => (Sounds::Both, vec![ClipSound::Mix, ClipSound::Data, ClipSound::Voice]),
        }
    }

    /// Up to where all of its sound is written.
    pub(super) fn written(&self) -> ClipSpan {
        self.data_to.min(self.voice_to)
    }

    /// The film begins, or goes on after a break, at its moment `at` now.
    pub(super) fn go_on(&mut self, at: ClipSpan) {
        if let Some(voice) = self.mic.as_mut().and_then(|mic| mic.voice.as_mut()) {
            voice.go_on(at);
        }
    }

    /// Makes the voice silence, or heard again.
    pub(super) fn mute(&mut self, is_muted: bool) {
        if let Some(mic) = &mut self.mic {
            mic.is_muted = is_muted;
            if let Some(voice) = &mut mic.voice {
                voice.mute(is_muted);
            }
        }
    }

    /// How the voice stands, for the chip of the film.
    pub(super) fn voice_now(&mut self) -> Option<VoiceNow> {
        let mic = self.mic.as_mut()?;
        let level = mic.voice.as_mut().map(Voice::level);
        mic.is_gone = !matches!(level, Some(Ok(_)));
        let level = level.and_then(Result::ok).unwrap_or(Percent::new(0));
        Some(VoiceNow { level, is_muted: mic.is_muted, is_gone: mic.is_gone })
    }

    /// Opens the microphone again once its card is back; the film is at `at` now.
    pub(super) fn look_for_card(&mut self, at: ClipSpan) {
        let Some(mic) = self.mic.as_mut().filter(|mic| mic.is_gone && mic.is_back()) else {
            return;
        };
        mic.open();
        self.go_on(at);
    }

    /// Writes the sound of `film` up to where it is.
    ///
    /// # Errors
    ///
    /// What the encoder or the disk refused. A sound that cannot be read is silence.
    pub(super) fn write(&mut self, film: &mut Film, until: &Until<'_>) -> Result<(), FilmError> {
        let settled = if until.is_end { until.film } else { behind(until.film) };
        let is_recorded = self.mic.as_ref().is_some_and(Mic::is_recorded);
        let voice_until = if is_recorded { settled } else { until.film };
        // by turns: one sound far ahead of the other is refused
        loop {
            let (data, voice) = (next(self.data_to, settled), next(self.voice_to, voice_until));
            if data.is_none() && voice.is_none() {
                return Ok(());
            }
            if let Some(span) = data {
                self.write_data(film, span, until.heard)?;
            }
            if let Some(span) = voice {
                self.write_voice(film, span, until.parts)?;
            }
        }
    }

    fn write_data(&mut self, film: &mut Film, span: [ClipSpan; 2], notes: &[Heard]) -> Result<(), FilmError> {
        if self.has_data {
            film.sound(Sound::Data, &self.data(span, notes))?;
        }
        self.data_to = span[1];
        Ok(())
    }

    fn write_voice(&mut self, film: &mut Film, span: [ClipSpan; 2], parts: &[Part]) -> Result<(), FilmError> {
        if self.mic.is_some() {
            film.sound(Sound::Voice, &self.voice(span, parts))?;
        }
        self.voice_to = span[1];
        Ok(())
    }

    fn data(&mut self, span: [ClipSpan; 2], notes: &[Heard]) -> Vec<f32> {
        let read = self.lanes.as_mut().and_then(|lanes| heard(notes, span, lanes.as_mut()).ok());
        of_length(read.unwrap_or_default(), span)
    }

    fn voice(&mut self, span: [ClipSpan; 2], parts: &[Part]) -> Vec<f32> {
        let read = match &mut self.mic {
            Some(mic) if mic.is_recorded() => mic.recorded(span, parts, self.lanes.as_deref_mut()),
            Some(Mic { voice: Some(voice), .. }) => voice.until(span[1]).unwrap_or_default(),
            _ => Vec::new(),
        };
        of_length(read, span)
    }
}

impl Mic {
    /// Opens the card. One that does not open counts as gone: the film goes on without a voice, and says so.
    fn open(&mut self) {
        let opened = self.source.as_deref().map(|source| Voice::open(source, &self.key));
        self.voice = opened.and_then(Result::ok);
        self.is_gone = self.voice.is_none();
        if let Some(voice) = &mut self.voice {
            voice.mute(self.is_muted);
        }
    }

    /// Whether the system names the card again.
    fn is_back(&self) -> bool {
        let cards = self.source.as_deref().map(VoiceSource::cards).unwrap_or_default();
        cards.iter().any(|card| card.key == self.key)
    }

    fn is_recorded(&self) -> bool {
        self.voice.as_ref().is_some_and(Voice::is_recorded)
    }

    /// The voice in `span` out of the take that has the card, by the session's time at which each part was filmed.
    fn recorded(&self, span: [ClipSpan; 2], parts: &[Part], lanes: Option<&mut (dyn LaneSounds + 'static)>) -> Vec<f32> {
        let mut sound = of_length(Vec::new(), span);
        let lane = self.commands.take_of_card(&self.key).filter(|_| !self.is_muted);
        let Some((lane, lanes)) = lane.zip(lanes) else { return sound };
        for part in parts.iter().filter_map(|part| part.within(span)) {
            let begins = values([span[0], part.from]);
            let length = values([part.from, part.to]);
            let Ok(asked) = u32::try_from(length / usize::from(SOUND_CHANNELS)) else {
                continue;
            };
            // a take that ended leaves silence
            let read = lanes.samples(lane, part.session, Count::new(asked)).unwrap_or_default();
            let room = sound.iter_mut().skip(begins).take(length);
            room.zip(read).for_each(|(into, sample)| *into = sample);
        }
        sound
    }
}

/// The moment [BEHIND] before `film`.
fn behind(film: ClipSpan) -> ClipSpan {
    ClipSpan::new(film.get().saturating_sub(BEHIND.get()))
}

/// The next stretch between `from` and `until`; `None` when there is nothing left.
fn next(from: ClipSpan, until: ClipSpan) -> Option<[ClipSpan; 2]> {
    let to = until.min(ClipSpan::new(from.get().saturating_add(STRETCH_MAX.get())));
    (from < to).then_some([from, to])
}

/// The sample at the moment `at`: whole numbers from the film's start, so no stretch loses one.
fn sample(at: ClipSpan) -> u64 {
    (u128::from(at.get()) * u128::from(SOUND_RATE) / 1_000_000_000) as u64
}

/// How many values the sound between two moments has, both channels counted.
fn values([from, to]: [ClipSpan; 2]) -> usize {
    let samples = sample(to).saturating_sub(sample(from));
    usize::try_from(samples).unwrap_or(0).saturating_mul(usize::from(SOUND_CHANNELS))
}

/// `sound` with exactly the length of `span`: what is missing is silence, so nothing after it moves.
fn of_length(mut sound: Vec<f32>, span: [ClipSpan; 2]) -> Vec<f32> {
    sound.resize(values(span), 0.0);
    sound
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretch_after_stretch_has_every_sample_once() {
        let end = ClipSpan::new(10_123_456_789);
        let mut at = ClipSpan::new(0);
        let mut written = 0;
        while let Some(span) = next(at, end) {
            written += of_length(vec![1.0; 7], span).len();
            at = span[1];
        }
        assert_eq!(written, values([ClipSpan::new(0), end]));
        assert_eq!(written, 485_925 * 2, "10.123 s at 48 kHz");
    }

    #[test]
    fn the_data_waits_for_a_second_and_never_before_the_start() {
        assert_eq!(behind(ClipSpan::new(400)), ClipSpan::new(0));
        assert_eq!(behind(ClipSpan::new(1_500_000_000)), ClipSpan::new(500_000_000));
    }
}
