//! A sound card's endpoint as the port hands it out: what its next recording takes, and its settings.

use super::format::{self, DefaultRate};
use super::remembered::Remembered;
use super::set_ups::PerCard;
use super::{BLOCK_ITEM, FORMAT_ITEM, MODE_ITEM, SessionNow, SoundError, SoundInput, SoundOpened, endpoint, listen};
use crate::readings::InputReadings;
use eventfull_audio_in::{
    AudioInput, AudioInputServer, EndpointOwned, Format, Mode, NoticeOwned, Period, ProbeOwned, RefusalOwned, SetupOwned, TakeOwned,
};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::InputFormat;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathOp};
use wire_weaver::call::Error;
use wire_weaver::shrink_wrap::SerializeShrinkWrapOwned;

/// What a card's next recording takes.
pub(super) struct Next {
    pub(super) format: Format,
    pub(super) period: Period,
    /// What was remembered of the card and is not offered any more.
    pub(super) missed: Option<InputFormat>,
}

/// A sound card's endpoint as the port hands it out: its server, and what a card nobody has set takes.
pub(super) struct Card<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    pub(super) server: Arc<AudioInputServer<I>>,
    pub(super) default_rate: DefaultRate,
    pub(super) remembered: Arc<Remembered>,
    pub(super) modes: Arc<PerCard<Mode>>,
    /// Whether the backend opens the card to probe it: then only a person's or an agent's ask probes it (REC-13).
    pub(super) opens_to_probe: bool,
}

impl<I> Card<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// The endpoint as the system lists it now.
    pub(super) fn endpoint(&self) -> Result<EndpointOwned, RefusalOwned> {
        endpoint(&**self.server.input(), self.server.id())
    }

    /// Whether its recordings share it with other programs.
    pub(super) fn is_shared(&self) -> bool {
        self.server.mode() == Mode::Shared
    }

    /// Whether its rates and bits are known, or are asked without opening it alone.
    pub(super) fn tells_rates(&self) -> bool {
        let opens_alone = || self.endpoint().is_ok_and(|endpoint| endpoint.offers(Mode::Exclusive));
        !self.opens_to_probe || self.server.probed().is_some() || !opens_alone()
    }

    /// [Self::next] as far as it is known without opening the card.
    pub(super) fn known(&self) -> Option<Next> {
        let is_known = self.is_shared() || self.server.format().is_some() || self.tells_rates();
        is_known.then(|| self.next().ok()).flatten()
    }

    /// What its next recording records at, as an input tells it: what it was used at last while the card was not asked.
    pub(super) fn told_format(&self) -> Option<InputFormat> {
        let known = self.known().map(|next| format::told(&next.format, next.period));
        known.or_else(|| self.remembered.last(self.server.id()))
    }

    /// Has the next recordings use the card in `mode`, which it offers.
    pub(super) fn set_mode(&self, mode: Mode) -> Result<(), Error> {
        write(&self.server, MODE_ITEM, &mode)?;
        self.modes.keep(self.server.id(), mode);
        Ok(())
    }

    /// What its next recording takes: the system's format where it shares the card, else the format chosen, else the one it was
    /// used at last (REC-22), else the first one for the default rate (REC-14).
    pub(super) fn next(&self) -> Result<Next, RefusalOwned> {
        let period = self.server.period();
        if self.is_shared() {
            let endpoint = self.endpoint()?;
            let shared = endpoint
                .shared()
                .ok_or_else(|| RefusalOwned::Unsupported { what: "the system does not share the sound card now".to_owned() })?;
            return Ok(Next { format: shared.format, period, missed: None });
        }
        if let Some(format) = self.server.format() {
            return Ok(Next { format, period, missed: None });
        }
        let last = self.remembered.last(self.server.id());
        let probe = self.server.probe()?;
        if let Some(last) = &last
            && let Some(format) = format::of(&probe.formats, last)
        {
            let period = format::period(last.block, probe.periods).unwrap_or(Period::Default);
            return Ok(Next { format, period, missed: None });
        }
        let wanted = self.default_rate.get();
        let first = format::first(&probe.formats, wanted);
        let format = first.ok_or_else(|| RefusalOwned::Unsupported { what: "the sound card takes no format".to_owned() })?;
        Ok(Next { format, period, missed: last })
    }

    /// Has the next recordings take `format` in blocks of `period`.
    pub(super) fn choose(&self, format: Format, period: Period) -> Result<(), Error> {
        write(&self.server, FORMAT_ITEM, &Some(format))?;
        write(&self.server, BLOCK_ITEM, &period)
    }

    /// Remembers that the card is used at `next`.
    pub(super) fn keep(&self, next: &Next) {
        self.remembered.keep(self.server.id(), format::told(&next.format, next.period), next.missed);
    }
}

/// Writes `value` to setting `item` of the endpoint of `server`, as a client does.
pub(super) fn write<I>(server: &AudioInputServer<I>, item: u32, value: &impl SerializeShrinkWrapOwned) -> Result<(), Error>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
{
    let bytes = value
        .to_ww_bytes_owned()
        .map_err(|e| Error::internal(format!("the setting does not encode: {e:?}")))?;
    let (cx, path) = (CallContext::local(), [item]);
    let written = pin!(server.request(&cx, &path, PathOp::Write(bytes)));
    // the server is in this process and keeps a setting at once
    match written.poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(answer) => answer.map(drop),
        Poll::Pending => Err(Error::internal("the sound card's server did not keep the setting at once")),
    }
}

/// `error` of a setting of the endpoint as a refusal.
pub(super) fn not_set(error: &Error) -> RefusalOwned {
    RefusalOwned::Backend {
        call: "setting the format".to_owned(),
        code: 0,
        text: error.to_string(),
    }
}

impl<I> SoundInput for Card<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    fn format(&self) -> Option<Format> {
        self.known().map(|next| next.format)
    }

    fn input_format(&self) -> Option<InputFormat> {
        self.told_format()
    }

    fn setup(&self) -> SetupOwned {
        self.server.setup()
    }

    fn probe(&self) -> Result<ProbeOwned, RefusalOwned> {
        self.server.probe()
    }

    fn notices(&self) -> Result<Vec<NoticeOwned>, RefusalOwned> {
        self.server.notices()
    }

    fn open(&self) -> Result<SoundOpened, SoundError> {
        self.record()
    }

    fn tell(&self, notice: NoticeOwned) {
        self.server.tell(notice);
    }

    fn keep_take(&self, take: TakeOwned) {
        self.server.keep_take(take);
    }

    fn take(&self) -> Option<TakeOwned> {
        self.server.take()
    }

    fn missed(&self) -> Option<InputFormat> {
        self.remembered.missed(self.server.id()).or_else(|| self.known()?.missed)
    }

    fn readings(self: Arc<Self>, source: SourceRefOwned, now: SessionNow) -> Arc<dyn InputReadings> {
        Arc::new(listen::Readings::new(self, source, now))
    }
}
