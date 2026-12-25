//! A sound card opened for a recording: taken over from the program that uses it, and left as it was when it does not
//! open.

use super::card::{Card, Next, not_set, write};
use super::listen::away;
use super::{BLOCK_ITEM, FORMAT_ITEM, SoundError, SoundOpened};
use eventfull_audio_in::{AudioInput, CaptureStream as _, Format, NoticeOwned, Period, RefusalOwned, SourceOwned};
use sw_api::sw_session_api::InputState;

impl<I> Card<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    /// Opens the endpoint for a recording. A card nobody has set takes its first format, and only once it opened: until
    /// then the default rate goes on to count.
    pub(super) fn record(&self) -> Result<SoundOpened, SoundError> {
        let next = self.next().map_err(SoundError::Refused)?;
        if self.is_shared() || self.server.format().is_some() {
            return self.open_at(&next);
        }
        let before = self.server.period();
        self.choose(next.format, next.period).map_err(|e| SoundError::Refused(not_set(&e)))?;
        self.open_at(&next).inspect_err(|_| self.unchoose(&next, before))
    }

    /// Has the card nobody has set stay so, as its recording at `next` did not open; `period` is the one before. A
    /// format chosen meanwhile stands.
    fn unchoose(&self, next: &Next, period: Period) {
        if self.server.format() == Some(next.format) {
            // a setting the server does not take back stays as the recording asked it, which was a format of the card
            write(&self.server, FORMAT_ITEM, &None::<Format>)
                .and_then(|()| write(&self.server, BLOCK_ITEM, &period))
                .ok();
        }
    }

    /// Opens the endpoint at `next`, the format set. A program that uses the card loses it; one that keeps it is told.
    fn open_at(&self, next: &Next) -> Result<SoundOpened, SoundError> {
        let server = &self.server;
        let blocking = server.notices().map_err(SoundError::Refused)?.into_iter().filter(NoticeOwned::blocks);
        let (held, blocking): (Vec<_>, Vec<_>) = blocking.partition(|notice| matches!(notice, NoticeOwned::Held { .. }));
        if !blocking.is_empty() {
            return Err(SoundError::Blocked(blocking));
        }
        let endpoint = self.endpoint().map_err(SoundError::Refused)?;
        let state = server.input().state(server.id()).map_err(SoundError::Refused)?;
        let stream = server.open().map_err(|refusal| kept(refusal, held))?;
        server.forget_told();
        if !self.is_shared() {
            // the system's format is no choice of the person
            self.keep(next);
        }
        let source = SourceOwned::new(stream.info().clone(), endpoint, state, String::new()).with_setup(server.setup());
        Ok(SoundOpened { stream: Box::new(stream), source })
    }
}

/// `refusal` of a card as a recording tells it: with the programs of `held` where they did not let it go.
fn kept(refusal: RefusalOwned, held: Vec<NoticeOwned>) -> SoundError {
    if !held.is_empty() && away(&refusal) == Some(InputState::Held) {
        return SoundError::Blocked(held);
    }
    SoundError::Refused(refusal)
}
