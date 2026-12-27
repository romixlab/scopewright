//! The microphone of a film (PLAT-82): a card opened for the person's voice, which goes into no project.
//!
//! A card the system shares is heard beside everybody who uses it, each voice with a shared stream of its own, whatever
//! mode its recordings are set to. A card that can only be had alone, or that a preview has alone, is opened through
//! its server, as a recording opens it: the voice joins the stream of the listeners there are, and leaves it to them.
//! No program loses its card to a film, and what the person set for the recordings of the card stays.

use super::card::{Card, not_set, write};
use super::{BLOCK_ITEM, FORMAT_ITEM, SOUND_KEY_PREFIX, SoundError, SoundOpened, SoundPort, SoundStream, clipped, key};
use crate::lock::locked;
use eventfull_audio_in::{
    Activity, AudioInput, AudioInputServer, CaptureStream, Captured, Consent, Format, Mode, NoticeOwned, Period, Presence, RefusalOwned,
    SessionOwned, SessionState, SourceOwned, StreamInfoOwned,
};
use std::collections::BTreeSet;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use sw_api::sw_devices_api::LOCATION_MAX;
use ww_si::Millis;

/// Longest a voice waits for another one to let go of a card that can only be had alone: the film takes the card over
/// from the menu that showed its level, which closes it a moment after it was asked to.
const HAND_OVER_MAX: Millis<u64> = Millis::new(500);

/// A sound card a voice can come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceCard {
    /// Its device key, [SOUND_KEY_PREFIX](super::SOUND_KEY_PREFIX) and its id.
    pub key: String,
    /// What the system calls it.
    pub name: String,
    /// A recording of a project has it: the voice is then read from there.
    pub is_recorded: bool,
}

/// A card opened for a voice.
pub enum VoiceOpened {
    /// Its stream, not yet started.
    Stream(SoundOpened),
    /// A recording of a project has the card, and its take holds the voice.
    Recorded,
}

/// The cards a voice can come from. Nothing listens before [VoiceSource::open].
pub trait VoiceSource: Send + Sync {
    /// The cards of this PC, by name.
    fn cards(&self) -> Vec<VoiceCard>;

    /// Opens the card `key`; the drop of its stream closes it.
    ///
    /// # Errors
    ///
    /// [SoundError] when the card is gone, held or denied.
    fn open(&self, key: &str) -> Result<VoiceOpened, SoundError>;
}

/// The keys of the cards a voice has alone, so that nobody takes such a voice for a recording of a project.
#[derive(Default)]
pub(super) struct Voices(Arc<Having>);

#[derive(Default)]
struct Having {
    keys: Mutex<BTreeSet<String>>,
    let_go: Condvar,
}

impl Voices {
    /// Whether a voice has the card `key` alone.
    fn has(&self, key: &str) -> bool {
        locked(&self.0.keys).contains(key)
    }

    /// Notes that a voice has the card `key` alone, until the answer drops; `None` where another one keeps it.
    fn take(&self, key: &str) -> Option<Taken> {
        let wait = Duration::from_millis(HAND_OVER_MAX.get());
        let waited = self.0.let_go.wait_timeout_while(locked(&self.0.keys), wait, |keys| keys.contains(key));
        let (mut keys, _late) = waited.expect("a panic while the voices' cards were held poisoned them");
        let is_new = keys.insert(key.to_owned());
        drop(keys);
        is_new.then(|| Taken { having: Arc::clone(&self.0), key: key.to_owned() })
    }
}

/// A card a voice has alone.
struct Taken {
    having: Arc<Having>,
    key: String,
}

impl Drop for Taken {
    fn drop(&mut self) {
        locked(&self.having.keys).remove(&self.key);
        self.having.let_go.notify_all();
    }
}

/// The stream of a voice that has its card alone.
struct Alone {
    // before `_taken`: the card is closed once it is told free
    stream: SoundStream,
    _taken: Taken,
}

impl CaptureStream for Alone {
    fn info(&self) -> &StreamInfoOwned {
        self.stream.info()
    }

    fn start(&mut self) -> Result<(), RefusalOwned> {
        self.stream.start()
    }

    fn stop(&mut self) -> Result<(), RefusalOwned> {
        self.stream.stop()
    }

    fn next(&mut self, wait: Duration) -> Result<Option<Captured<'_>>, RefusalOwned> {
        self.stream.next(wait)
    }
}

impl<I> Card<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// The programs that use the card, as a refusal names them; `None` while it is free.
    fn users(&self) -> Result<Option<SoundError>, SoundError> {
        let users = self.server.in_use().map_err(SoundError::Refused)?;
        let sessions = users.into_iter().map(|user| SessionOwned {
            process: user.process,
            name: user.name.or(user.through).unwrap_or_default(),
            state: SessionState::Active,
        });
        let sessions: Vec<_> = sessions.collect();
        Ok((!sessions.is_empty()).then(|| SoundError::Blocked(vec![NoticeOwned::Held { sessions }])))
    }

    /// `refusal` of the card, with the names of the programs that keep it where that is why.
    fn why(&self, refusal: RefusalOwned) -> SoundError {
        let named = match refusal {
            // a card that does not tell who uses it is refused without a name
            RefusalOwned::InUse => self.users().ok().flatten(),
            _ => None,
        };
        named.unwrap_or(SoundError::Refused(refusal))
    }

    /// `stream` of the card with its source.
    fn voiced(&self, stream: SoundStream) -> Result<SoundOpened, RefusalOwned> {
        let (endpoint, state) = (self.endpoint()?, self.server.input().state(self.server.id())?);
        let source = SourceOwned::new(stream.info().clone(), endpoint, state, String::new()).with_setup(self.server.setup());
        Ok(SoundOpened { stream, source })
    }

    /// Opens the card beside the programs that share it.
    fn hear_shared(&self) -> Result<SoundOpened, SoundError> {
        let stream = self.server.input().open_shared(self.server.id(), Period::Default);
        let stream = stream.map_err(|refusal| self.why(refusal))?;
        self.voiced(Box::new(stream)).map_err(SoundError::Refused)
    }

    /// Opens the card alone, at what its next recording takes. A card nobody has set stays so.
    fn hear_alone(&self) -> Result<SoundOpened, SoundError> {
        // before the card is asked for its formats, which may open it
        if let Some(held) = self.users()? {
            return Err(held);
        }
        let next = self.next().map_err(SoundError::Refused)?;
        let (chosen, period) = (self.server.format(), self.server.period());
        if chosen.is_none() {
            self.choose(next.format, next.period).map_err(|e| SoundError::Refused(not_set(&e)))?;
        }
        let stream = self.server.open();
        if chosen.is_none() && self.server.format() == Some(next.format) {
            // a setting the server does not take back stays as the voice asked it, which is a format of the card
            write(&self.server, FORMAT_ITEM, &None::<Format>)
                .and_then(|()| write(&self.server, BLOCK_ITEM, &period))
                .ok();
        }
        let stream = stream.map_err(|refusal| self.why(refusal))?;
        self.voiced(Box::new(stream)).map_err(SoundError::Refused)
    }
}

impl<I> SoundPort<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// Whether a recording of a project has the card `key`; a card nobody asked for has no server, so none.
    fn is_recorded(&self, key: &str) -> bool {
        let held = self.shared.held();
        let server = held.servers.iter().find(|(known, ..)| known == key).map(|(_, server, _)| Arc::clone(server));
        drop(held);
        server.is_some_and(|server| server.activity() == Activity::Recording) && !self.shared.voices.has(key)
    }

    /// The card `key`, whether or not it is connected.
    fn voice_card(&self, key: &str) -> Result<Card<I>, SoundError> {
        let gone = || {
            let id = key.strip_prefix(SOUND_KEY_PREFIX).unwrap_or(key).to_owned();
            SoundError::Refused(RefusalOwned::NoSuchEndpoint { id })
        };
        let server: Arc<AudioInputServer<I>> = self.server(key).ok_or_else(gone)?;
        Ok(Card {
            server,
            default_rate: self.default_rate.clone(),
            remembered: Arc::clone(&self.remembered),
            modes: Arc::clone(&self.modes),
            opens_to_probe: !self.probes_changes,
        })
    }

    /// Opens `card` of `key`, which nobody else can have meanwhile.
    fn open_alone(&self, key: &str, card: &Card<I>) -> Result<SoundOpened, SoundError> {
        let taken = self.shared.voices.take(key).ok_or_else(|| {
            let what = "another video has the microphone".to_owned();
            SoundError::Refused(RefusalOwned::WrongState { what })
        })?;
        let SoundOpened { stream, source } = card.hear_alone()?;
        let stream = Box::new(Alone { stream, _taken: taken });
        Ok(SoundOpened { stream, source })
    }
}

impl<I> VoiceSource for SoundPort<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    fn cards(&self) -> Vec<VoiceCard> {
        let (endpoints, _sound) = self.shared.endpoints();
        let present = endpoints.iter().filter(|endpoint| endpoint.presence == Presence::Active);
        let card = present.map(|endpoint| {
            let key = key(endpoint);
            VoiceCard {
                name: clipped::<LOCATION_MAX>(&endpoint.name),
                is_recorded: self.is_recorded(&key),
                key,
            }
        });
        let mut cards: Vec<_> = card.collect();
        cards.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.key.cmp(&b.key)));
        cards
    }

    fn open(&self, key: &str) -> Result<VoiceOpened, SoundError> {
        let card = self.voice_card(key)?;
        if self.is_recorded(key) {
            return Ok(VoiceOpened::Recorded);
        }
        if card.server.state().map_err(SoundError::Refused)?.consent == Consent::Denied {
            return Err(SoundError::Refused(RefusalOwned::ConsentDenied));
        }
        let is_shared = card.endpoint().map_err(SoundError::Refused)?.offers(Mode::Shared);
        let shared = is_shared.then(|| card.hear_shared());
        // a preview may have the card alone, whatever the system would share
        let is_final = |shared: &Result<SoundOpened, SoundError>| shared.is_ok() || card.server.activity() != Activity::Listening;
        let opened = shared.filter(is_final).unwrap_or_else(|| self.open_alone(key, &card));
        match opened {
            Ok(opened) => Ok(VoiceOpened::Stream(opened)),
            // a recording took the card since it was asked for one
            Err(_) if self.is_recorded(key) => Ok(VoiceOpened::Recorded),
            Err(error) => Err(error),
        }
    }
}
