//! A sound card as an input of the session (REC-13): what it is, its levels without a recording, its rate and bits.
//!
//! The card's server keeps one stream for everybody who listens; a recording at the same rate and bits joins it, and it
//! closes a moment after the last one left. A follower waits beside a card another program uses, or that is unplugged,
//! and listens by itself once it can. A card the system shares is listened to together with the other programs, which
//! never opens it alone (REC-23).

use super::format;
use super::{Card, SessionNow, SoundInput as _, clipped, sharing};
use crate::readings::{InputReadings, ReadingsError};
use eventfull_audio_in::{
    Activity, AudioInput, Format, HolderOwned, Mode, Period, Presence, RefusalOwned, SameDeviceOwned, SessionOwned, StateOwned, UserOwned,
    users,
};
use std::sync::Arc;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::{
    INPUT_CHOICES_MAX, INPUT_USERS_MAX, InputChoiceOwned, InputFormat, InputInfoOwned, InputMode, InputScaleOwned, InputState,
    InputUserOwned, SOURCE_NAME_MAX, SourceReadingOwned, WhenBack,
};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::shrink_wrap::MaxLen;
use ww_si::Millis;

/// The processes that stream for a sound server, whose session manager may hold the reservation in another one.
const SERVERS: [&str; 4] = ["pipewire", "pipewire-pulse", "wireplumber", "pulseaudio"];

/// The endpoint of `card` as the input `source` of a session.
pub(super) struct Readings<I: AudioInput<Stream: Send> + Send + Sync + 'static>(Arc<Input<I>>);

/// What the calls and the followers of an input share.
struct Input<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    card: Arc<Card<I>>,
    source: SourceRefOwned,
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "only a follower reads the time, and the web has none")
    )]
    now: SessionNow,
}

impl<I> Readings<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// `card` as `source`; `now` tells the session's time.
    pub(super) fn new(card: Arc<Card<I>>, source: SourceRefOwned, now: SessionNow) -> Self {
        Self(Arc::new(Input { card, source, now }))
    }
}

impl<I> InputReadings for Readings<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    fn info(&self) -> BoxFuture<'_, Result<InputInfoOwned, ReadingsError>> {
        let input = Arc::clone(&self.0);
        Box::pin(async move { off_thread(move || input.info()).await?.map_err(refused) })
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn follow(&self, every: Millis<u32>, take_over: bool) -> BoxFuture<'_, Result<ItemStream<SourceReadingOwned>, ReadingsError>> {
        let input = Arc::clone(&self.0);
        Box::pin(follower::start(input, every, take_over))
    }

    /// The web reaches no sound card.
    #[cfg(target_arch = "wasm32")]
    fn follow(&self, _every: Millis<u32>, _take_over: bool) -> BoxFuture<'_, Result<ItemStream<SourceReadingOwned>, ReadingsError>> {
        Box::pin(core::future::ready(Err(ReadingsError::NotOffered)))
    }

    fn set_format(&self, format: InputFormat) -> BoxFuture<'_, Result<(), ReadingsError>> {
        let input = Arc::clone(&self.0);
        Box::pin(async move { off_thread(move || input.set_format(&format)).await? })
    }

    fn set_mode(&self, mode: InputMode) -> BoxFuture<'_, Result<(), ReadingsError>> {
        let input = Arc::clone(&self.0);
        Box::pin(async move { off_thread(move || input.set_mode(mode)).await? })
    }

    fn ask_rates(&self) -> BoxFuture<'_, Result<(), ReadingsError>> {
        let input = Arc::clone(&self.0);
        Box::pin(async move { off_thread(move || input.card.server.probe()).await?.map(drop).map_err(refused) })
    }
}

impl<I> Input<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// What the input is now.
    fn info(&self) -> Result<InputInfoOwned, RefusalOwned> {
        let server = &self.card.server;
        // read once, so that a card unplugged meanwhile is no fault
        let now = match server.state() {
            Ok(now) => Some(now).filter(|now| now.presence == Presence::Active),
            Err(refusal) if away(&refusal) == Some(InputState::Absent) => None,
            Err(refusal) => return Err(refusal),
        };
        // gone meanwhile: not shared
        let endpoint = self.card.endpoint().ok();
        let levels = now.as_ref().and_then(|now| now.engine);
        let users = now.as_ref().map(|now| users(now, std::process::id())).unwrap_or_default();
        let state = match server.activity() {
            _ if now.is_none() => InputState::Absent,
            Activity::Listening | Activity::Recording => InputState::Listening,
            // programs that share a card do not keep it from a recording that shares it too
            Activity::Closed | Activity::Unknown(_) if users.is_empty() || self.card.is_shared() => InputState::Closed,
            Activity::Closed | Activity::Unknown(_) => InputState::Held,
        };
        let (state, formats) = self.formats(state)?;
        let same_device = now.map(staying).unwrap_or_default();
        let next = self.card.known();
        Ok(InputInfoOwned {
            source: self.source.clone(),
            state,
            users: told_users(users),
            scale: InputScaleOwned::FullScale,
            format: self.card.told_format(),
            choices: choices(&formats, &same_device),
            second: next.as_ref().map(|next| format::second(&next.format)),
            when_back: WhenBack::Resume,
            recording: None,
            listens_when_asked: true,
            mode: if self.card.is_shared() {
                InputMode::Shared
            } else {
                InputMode::Exclusive
            },
            sharing: endpoint.as_ref().and_then(|endpoint| sharing(endpoint, levels)),
            asks_rates: !self.card.tells_rates(),
            // the system chooses the format of a card it shares
            missed: self.card.missed().filter(|_| !self.card.is_shared()),
            stuck: None,
        })
    }

    /// The formats the card offers a recording, and where the input stands by what the card answered: none while the
    /// system's one counts, nor before a card was asked that opens for it.
    fn formats(&self, state: InputState) -> Result<(InputState, Vec<Format>), RefusalOwned> {
        if self.card.is_shared() || !self.card.tells_rates() {
            return Ok((state, Vec::new()));
        }
        match self.card.server.probe() {
            Ok(probe) => Ok((state, probe.formats)),
            // a card that is held or gone may not tell them: the input still says where it stands
            Err(_untold) if matches!(state, InputState::Absent | InputState::Held) => Ok((state, Vec::new())),
            Err(refusal) => Ok((away(&refusal).ok_or(refusal)?, Vec::new())),
        }
    }

    /// Sets how the next recordings use the card.
    fn set_mode(&self, mode: InputMode) -> Result<(), ReadingsError> {
        let mode = match mode {
            InputMode::Exclusive => Mode::Exclusive,
            InputMode::Shared => Mode::Shared,
            InputMode::Unknown(_) => return Err(ReadingsError::NotOffered),
        };
        if !self.card.endpoint().map_err(refused)?.offers(mode) {
            return Err(ReadingsError::NotOffered);
        }
        self.card.set_mode(mode).map_err(ReadingsError::Device)
    }

    /// Sets what the next recordings take. Who listens goes on, at the new rate and bits.
    fn set_format(&self, asked: &InputFormat) -> Result<(), ReadingsError> {
        let server = &self.card.server;
        if self.card.is_shared() {
            // the system says what a shared recording is made at
            return Err(ReadingsError::NoSuchFormat);
        }
        let probe = server.probe().map_err(refused)?;
        let format = format::of(&probe.formats, asked).ok_or(ReadingsError::NoSuchFormat)?;
        let period = format::period(asked.block, probe.periods).ok_or(ReadingsError::NoSuchFormat)?;
        if server.format() != Some(format) || server.period() != period {
            self.relisten(format, period)?;
            self.card.choose(format, period).map_err(ReadingsError::Device)?;
        }
        self.card.remembered.choose(server.id(), format::told(&format, period));
        Ok(())
    }

    /// Has those who listen to the card alone hear it at `format` from now on. A card that refuses it keeps the old one,
    /// for them and for the next recording. A shared stream runs at the system's rate, so it goes on as it is.
    fn relisten(&self, format: Format, period: Period) -> Result<(), ReadingsError> {
        let server = &self.card.server;
        let listens_alone = || server.metering().counters().is_some_and(|counters| counters.info.mode == Mode::Exclusive);
        if server.activity() == Activity::Listening && listens_alone() {
            drop(server.listen(format, period, false).map_err(refused)?);
        }
        Ok(())
    }
}

/// The other endpoints of the device in `state` with the programs that keep them while this one opens: a sound server
/// that holds the device's reservation gives the whole device to a recording, so its streams there hold nothing.
fn staying(state: StateOwned) -> Vec<SameDeviceOwned> {
    let StateOwned { mut same_device, reserved, .. } = state;
    if let Some(holder) = &reserved {
        for other in &mut same_device {
            other.sessions.retain(|session| !yields(session, holder));
        }
    }
    same_device
}

/// Whether `session` ends as `holder` gives up the device's reservation.
fn yields(session: &SessionOwned, holder: &HolderOwned) -> bool {
    let is_server = |name: &str| SERVERS.contains(&name);
    holder.process == Some(session.process) || (is_server(&holder.process_name) && is_server(&session.name))
}

/// The rates and bits of `formats`, each with why it cannot be chosen now: another endpoint of the same device, one of
/// `same_device`, holds the device at another rate.
fn choices(formats: &[Format], same_device: &[SameDeviceOwned]) -> MaxLen<Vec<InputChoiceOwned>, INPUT_CHOICES_MAX> {
    let choice = |(rate, bits)| {
        let holder = same_device.iter().find(|other| other.blocks(rate));
        InputChoiceOwned {
            rate: format::rate(rate),
            bits: Some(bits),
            refused: holder.map(|holder| short(&holder.to_string())),
        }
    };
    let choices = format::offered(formats).into_iter().take(INPUT_CHOICES_MAX).map(choice).collect();
    MaxLen::new(choices).expect("cut to what an input lists")
}

/// `users` as an input tells them, at most [INPUT_USERS_MAX].
fn told_users(users: Vec<UserOwned>) -> MaxLen<Vec<InputUserOwned>, INPUT_USERS_MAX> {
    let told = |user: UserOwned| InputUserOwned {
        name: user.name.as_deref().map(short::<SOURCE_NAME_MAX>),
        through: user.through.as_deref().map(short::<SOURCE_NAME_MAX>),
    };
    let users = users.into_iter().take(INPUT_USERS_MAX).map(told).collect();
    MaxLen::new(users).expect("cut to what an input lists")
}

/// `text`, clipped to `N` bytes.
fn short<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(clipped::<N>(text)).expect("clipped to it")
}

/// Where an input stands whose stream did not open because of `refusal`; `None` for a refusal that is a fault.
pub(super) fn away(refusal: &RefusalOwned) -> Option<InputState> {
    match refusal {
        RefusalOwned::Held { .. } | RefusalOwned::InUse => Some(InputState::Held),
        // the same device's output holds it at another rate
        RefusalOwned::FormatRefused { held, .. } if !held.is_empty() => Some(InputState::Held),
        RefusalOwned::EndpointGone | RefusalOwned::NoSuchEndpoint { .. } => Some(InputState::Absent),
        _ => None,
    }
}

/// `refusal` as the answer of a call.
fn refused(refusal: RefusalOwned) -> ReadingsError {
    match away(&refusal) {
        Some(InputState::Held) => ReadingsError::InUse,
        _ => ReadingsError::Device(Error::unavailable(refusal)),
    }
}

/// Runs `work`, which waits for the card, on a thread of its own.
#[cfg(not(target_arch = "wasm32"))]
async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Result<T, ReadingsError> {
    let (answer, answered) = tokio::sync::oneshot::channel();
    let ask = move || {
        // nobody waits any more when the call was dropped
        let _dropped = answer.send(work());
    };
    let thread = std::thread::Builder::new().name("sound-ask".to_owned()).spawn(ask);
    thread.map_err(|e| ReadingsError::Device(Error::internal(e)))?;
    answered.await.map_err(|e| ReadingsError::Device(Error::internal(e)))
}

/// Runs `work` here: the web has no thread to spare, and no sound card that lets it wait.
#[cfg(target_arch = "wasm32")]
fn off_thread<T>(work: impl FnOnce() -> T) -> core::future::Ready<Result<T, ReadingsError>> {
    core::future::ready(Ok(work()))
}

#[cfg(not(target_arch = "wasm32"))]
mod follower;
