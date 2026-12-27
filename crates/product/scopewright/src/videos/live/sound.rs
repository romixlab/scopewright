//! The sound of a film while it is made: what the playhead passed, and the person's voice, a second after another.

use eventfull_export_video::{SOUND_CHANNELS, SOUND_RATE, Sound, Sounds};
use std::collections::VecDeque;
use std::sync::Arc;
use sw_api::sw_api_types::TrackId;
use sw_api::sw_picture_api::video::{ClipSound, ClipSpan};
use sw_commands::{Commands, FilmWanted};
use sw_devices::VoiceSource;
use sw_video::{Film, FilmError, Heard, LaneSounds, Voice, heard};
use ww_si::{Count, Nanos, Percent};

use super::notes::Part;
use super::take::Mute;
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
    /// When the voice was muted and heard again: it is written up to two seconds after it was spoken. The first one holds for
    /// all before it that is not written.
    mutes: VecDeque<Mute>,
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
    /// The lane of the recording that has the card, or had it last, for what is not written yet.
    take: Option<TrackId>,
    /// The moment of the film at which that recording was found to have ended.
    take_ended: Option<ClipSpan>,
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
                take: None,
                take_ended: None,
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
            mutes: VecDeque::new(),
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

    /// Makes the voice silence, or heard again, from the moments of `mutes` on.
    pub(super) fn mute(&mut self, mutes: Vec<Mute>) {
        let (Some(mic), Some(last)) = (&mut self.mic, mutes.last()) else {
            return;
        };
        mic.is_muted = last.is_muted;
        if let Some(voice) = &mut mic.voice {
            voice.mute(last.is_muted);
        }
        self.mutes.extend(mutes);
    }

    /// Closes the microphone: nobody is heard any more.
    pub(super) fn close(&mut self) {
        self.mic = None;
    }

    /// How the voice stands, for the chip of the film.
    pub(super) fn voice_now(&mut self) -> Option<VoiceNow> {
        let mic = self.mic.as_mut()?;
        let level = mic.voice.as_mut().map(Voice::level);
        mic.is_gone = !matches!(level, Some(Ok(_)));
        let level = level.and_then(Result::ok).unwrap_or(Percent::new(0));
        Some(VoiceNow { level, is_muted: mic.is_muted, is_gone: mic.is_gone })
    }

    /// Opens the microphone again once its card is back and the silence up to `at`, where the film is now, is written.
    pub(super) fn look_for_card(&mut self, at: ClipSpan) {
        if self.voice_to < at {
            return;
        }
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
        if let Some(mic) = &mut self.mic {
            mic.follow_take(until.film);
        }
        let settled = if until.is_end { until.film } else { behind(until.film) };
        let is_recorded = self.mic.as_ref().is_some_and(Mic::is_recorded);
        let voice_until = if is_recorded { settled } else { until.film };
        // by turns: one sound far ahead of the other is refused
        while self.write_step(film, until, [settled, voice_until])? {}
        if let Some(mic) = &mut self.mic {
            mic.leave_take(self.voice_to);
        }
        Ok(())
    }

    /// Writes the next step of the data's sound and of the voice, up to `ends`; whether there was one.
    fn write_step(&mut self, film: &mut Film, until: &Until<'_>, ends: [ClipSpan; 2]) -> Result<bool, FilmError> {
        let (data, voice) = (next(self.data_to, ends[0]), next(self.voice_to, ends[1]));
        if let Some(span) = data {
            self.write_data(film, span, until.heard)?;
        }
        if let Some(span) = voice {
            self.write_voice(film, span, until.parts)?;
        }
        Ok(data.is_some() || voice.is_some())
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
        let mut sound = of_length(read, span);
        silence(&mut sound, span, &self.mutes);
        while self.mutes.get(1).is_some_and(|next| next.at <= span[1]) {
            self.mutes.pop_front();
        }
        sound
    }
}

/// Makes what was spoken in `span` while the voice was muted silence in `sound`.
fn silence(sound: &mut [f32], span: [ClipSpan; 2], mutes: &VecDeque<Mute>) {
    let ends = mutes.iter().skip(1).map(|next| next.at).chain([span[1]]);
    for (mute, end) in mutes.iter().zip(ends).filter(|(mute, _)| mute.is_muted) {
        let (from, to) = (mute.at.max(span[0]), end.min(span[1]));
        let (begins, length) = (values([span[0], from]), values([from, to]));
        sound.iter_mut().skip(begins).take(length).for_each(|sample| *sample = 0.0);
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

    /// Looks which recording has the card, with the film at `film`.
    fn follow_take(&mut self, film: ClipSpan) {
        if !self.is_recorded() {
            return;
        }
        match self.commands.take_of_card(&self.key) {
            Some(lane) => (self.take, self.take_ended) = (Some(lane), None),
            None => {
                self.take_ended.get_or_insert(film);
            }
        }
    }

    /// Lets go of a recording that ended once the voice is written up to there: the card is free, and is opened next.
    fn leave_take(&mut self, voice_to: ClipSpan) {
        if self.take_ended.is_some_and(|ended| ended <= voice_to) {
            (self.voice, self.take, self.take_ended) = (None, None, None);
            self.is_gone = true;
        }
    }

    fn is_recorded(&self) -> bool {
        self.voice.as_ref().is_some_and(Voice::is_recorded)
    }

    /// The voice in `span` out of the take that has the card, by the session's time at which each part was filmed.
    fn recorded(&self, span: [ClipSpan; 2], parts: &[Part], lanes: Option<&mut (dyn LaneSounds + 'static)>) -> Vec<f32> {
        let mut sound = of_length(Vec::new(), span);
        let Some((lane, lanes)) = self.take.zip(lanes) else { return sound };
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
    fn what_was_said_while_muted_is_silent_however_late_it_is_written() {
        let at = |millis: u64| ClipSpan::new(millis * 1_000_000);
        let mute = |millis, is_muted| Mute { at: at(millis), is_muted };
        // muted and heard again before the second in which it was spoken is written
        let mutes = VecDeque::from([mute(1_250, true), mute(1_500, false), mute(1_750, true)]);
        let span = [at(1_000), at(2_000)];
        let mut sound = of_length(Vec::new(), span);
        sound.fill(1.0);
        silence(&mut sound, span, &mutes);
        let quarter = sound.len() / 4;
        let heard: Vec<bool> = sound.chunks(quarter).map(|part| part.iter().all(|sample| *sample == 1.0)).collect();
        let silent: Vec<bool> = sound.chunks(quarter).map(|part| part.iter().all(|sample| *sample == 0.0)).collect();
        assert_eq!(heard, [true, false, true, false]);
        assert_eq!(silent, [false, true, false, true]);
    }

    #[test]
    fn the_data_waits_for_a_second_and_never_before_the_start() {
        assert_eq!(behind(ClipSpan::new(400)), ClipSpan::new(0));
        assert_eq!(behind(ClipSpan::new(1_500_000_000)), ClipSpan::new(500_000_000));
    }
}
