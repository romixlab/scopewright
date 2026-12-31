//! The fake's consoles: streams of what a test feeds them.

use crate::ReceivedOwned;
use crate::local::Console;
use futures_lite::{StreamExt as _, stream};
use std::sync::{Mutex, PoisonError};
use sw_fake_streams::{fed, room};
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ErrorKind, ItemStream, item_stream};
use wire_weaver::stream::{Cursor, Positioned, Run, Session};
use ww_si::{Overflow, Prefix, Rounding, Second, Timed};

/// The consoles a fake has.
pub const CONSOLES: usize = 2;

/// The session the positions of a console's `bytes` are in.
const BYTES_SESSION: u32 = 1;

/// One console of the fake. Each of its streams sends every item it was fed, from the first on, whenever it is opened,
/// then waits for more; it ends once the fake is dropped.
#[derive(Debug, Default)]
pub struct FakeConsole {
    received: watch::Sender<Vec<ReceivedOwned>>,
    level: watch::Sender<Vec<Timed<bool>>>,
    bytes: watch::Sender<Vec<Positioned<u8>>>,
    /// What its streams answer in place of opening.
    refusal: Mutex<Option<ErrorKind>>,
}

impl FakeConsole {
    /// Receives a chunk of `text`; chunks are numbered from 0.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) chunks.
    pub fn receive(&self, text: &str) {
        self.received.send_modify(|fed| {
            let number = u32::try_from(room(fed)).expect("FED_MAX fits u32");
            fed.push(ReceivedOwned { number, text: text.to_owned() });
        });
    }

    /// Changes the line's level, at a time of the device's clock.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) changes.
    pub fn change(&self, level: Timed<bool>) {
        self.level.send_modify(|fed| {
            room(fed);
            fed.push(level);
        });
    }

    /// Has its streams answer an error of `kind` from now on, in the words a client gives a device's answer; `None` has
    /// them open again.
    pub fn refuse(&self, kind: Option<ErrorKind>) {
        *self.refusal.lock().unwrap_or_else(PoisonError::into_inner) = kind;
    }

    /// The error its streams answer now, if any.
    fn opens(&self) -> Result<(), Error> {
        let refusal = *self.refusal.lock().unwrap_or_else(PoisonError::into_inner);
        refusal.map_or(Ok(()), |kind| {
            Err(Error::new(kind, format!("Remote device returned {kind:?} at item site 2 (handler)")))
        })
    }

    /// How many follow its level now.
    pub fn level_followers(&self) -> usize {
        self.level.receiver_count()
    }
}

impl FakeConsole {
    /// Receives `bytes`, the first at `at` on the device's clock and each next one a microsecond later; positions count
    /// bytes from 0.
    ///
    /// # Panics
    ///
    /// Past [FED_MAX](crate::FED_MAX) bytes.
    pub fn receive_bytes(&self, at: Second, bytes: &[u8]) {
        let micros = at.to_in::<u32>(Prefix::Micro, Rounding::Truncate, Overflow::Wrap).unwrap_or(0);
        self.bytes.send_modify(|fed| {
            for (nth, byte) in (0_u32..).zip(bytes) {
                let pos = u64::try_from(room(fed)).expect("FED_MAX fits u64");
                let t = Some(Second::micro(micros.wrapping_add(nth)));
                fed.push(Positioned::Item {
                    pos,
                    units: 1,
                    t,
                    clock_epoch: None,
                    run: Run::Live,
                    value: *byte,
                });
            }
        });
    }

    /// The bytes fed, from position `from` on, after the session they are in.
    fn bytes_from(&self, from: u64) -> ItemStream<Positioned<u8>> {
        let session = Positioned::Session(Session::new(BYTES_SESSION, from));
        let skip = usize::try_from(from).unwrap_or(usize::MAX);
        item_stream(stream::once(Ok(session)).chain(fed(&self.bytes).skip(skip)))
    }
}

impl Console for &FakeConsole {
    async fn received(&self, _cx: &CallContext) -> Result<ItemStream<ReceivedOwned>, Error> {
        self.opens()?;
        Ok(fed(&self.received))
    }

    async fn level(&self, _cx: &CallContext) -> Result<ItemStream<Timed<bool>>, Error> {
        self.opens()?;
        Ok(fed(&self.level))
    }

    async fn bytes(&self, _cx: &CallContext) -> Result<ItemStream<Positioned<u8>>, Error> {
        self.opens()?;
        Ok(self.bytes_from(0))
    }

    async fn bytes_resume(&self, _cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<u8>>, Error> {
        match cursor.session {
            BYTES_SESSION => Ok(self.bytes_from(cursor.pos)),
            _ => Ok(self.bytes_from(0)),
        }
    }
}
