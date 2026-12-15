//! [FakeNumbers]: a second fake device, with a counted stream that resumes, a sink that keeps what it gets, and two
//! batched streams whose items each carry their own device time.

use crate::TICKS;
use crate::feed::room;
use futures_lite::{StreamExt as _, stream};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ItemSource, ItemStream, item_stream, next_item};
use wire_weaver::stream::{Cursor, Positioned, Run, Session, Timed};
use ww_api::prelude::*;
use ww_api::ww_error::{CommonErrorOwned, DetailOwned};
use ww_self::ApiBundleOwned;
use ww_si::origins::DeviceMicros;
use ww_si::prefix::One;
use ww_si::units::Item;
use ww_si::{Fixed, Index, Micros};

ww_codegen!(crate::numbers::FakeNumbersApi, bundle = "no_docs");

/// A device that counts with positions and takes numbers.
#[ww_api_root]
#[effect(read)]
pub trait FakeNumbersApi {
    /// A count from 1 up to [TICKS], each at its position from 0; a resume goes on from its cursor.
    #[counted]
    stream!(numbered: u32);
    /// Numbers written to the device, kept in order.
    #[effect(actuate)]
    sink!(written: u32);
    /// A count from 1 up to [TICKS] in batches, each at its position from 0 and taken at its own [sample_time].
    #[counted]
    #[batched]
    stream!(sampled: u32);
    /// The count of `sampled` in batches, without positions.
    #[batched]
    stream!(burst: u32);
}

mod local {
    wire_weaver::ww_codegen!(crate::numbers::FakeNumbersApi, local_trait = "FakeNumbersLocal");
}
use local::{FakeNumbersLocal, FakeNumbersLocalByPath};

/// The session of `numbered`'s positions: the fake never restarts, so it has one.
pub const NUMBERED_SESSION: u32 = 1;

/// When the device took the first sample of `sampled` and `burst`.
pub const SAMPLE_T0: DeviceMicros<u64> = DeviceMicros::from_raw(1_000);
/// The device time between two samples of `sampled` and `burst`.
pub const SAMPLE_STEP: Micros<u64> = Micros::new(250);

/// When the device took the sample at position `pos` of `sampled`, the `pos`-th of `burst`.
pub fn sample_time(pos: Index<Item, u64>) -> DeviceMicros<u64> {
    DeviceMicros::from_raw(SAMPLE_T0.raw() + pos.get() * SAMPLE_STEP.get())
}

/// The numbers the `written` sink got, oldest first, up to [FED_MAX](crate::FED_MAX).
#[derive(Debug, Default)]
struct Written(Mutex<Vec<u32>>);

impl Written {
    /// The numbers; a panic while another holder had them leaves whole numbers, so a poisoned list is read as it is.
    fn held(&self) -> std::sync::MutexGuard<'_, Vec<u32>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The state as the generated root serves it.
struct Served(Arc<Written>);

impl FakeNumbersLocal for Served {
    async fn numbered(&self, _cx: &CallContext) -> Result<ItemStream<Positioned<u32>>, Error> {
        numbered(Cursor { session: NUMBERED_SESSION, pos: 0 })
    }

    async fn numbered_resume(&self, _cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<u32>>, Error> {
        numbered(cursor)
    }

    async fn sampled(&self, _cx: &CallContext) -> Result<ItemStream<Positioned<u32, DeviceMicros<u64>>>, Error> {
        sampled(Cursor { session: NUMBERED_SESSION, pos: 0 })
    }

    async fn sampled_resume(&self, _cx: &CallContext, cursor: Cursor) -> Result<ItemStream<Positioned<u32, DeviceMicros<u64>>>, Error> {
        sampled(cursor)
    }

    async fn burst(&self, _cx: &CallContext) -> Result<ItemStream<Timed<u32, DeviceMicros<u64>>>, Error> {
        let samples = (0..u64::from(TICKS)).map(|pos| {
            let pos = Index::new(pos);
            Ok(Timed::new(sample_time(pos), count_at(pos).get()))
        });
        Ok(item_stream(stream::iter(samples)))
    }

    async fn written(&self, _cx: &CallContext, mut items: ItemSource<u32>) -> Result<(), Error> {
        while let Some(number) = next_item(&mut items).await {
            let mut written = self.0.held();
            room(&written);
            written.push(number);
        }
        Ok(())
    }
}

/// `numbered` from `cursor` on: its session, then each count at its position, `n` at `n - 1`.
fn numbered(cursor: Cursor) -> Result<ItemStream<Positioned<u32>>, Error> {
    let session = session_at(cursor)?;
    let counts = (cursor.pos..u64::from(TICKS)).map(|pos| {
        let pos = Index::new(pos);
        Ok(Positioned::item(pos.get(), count_at(pos).get()))
    });
    Ok(item_stream(stream::once(Ok(session)).chain(stream::iter(counts))))
}

/// `sampled` from `cursor` on: its session, then each count at its position and its [sample_time].
fn sampled(cursor: Cursor) -> Result<ItemStream<Positioned<u32, DeviceMicros<u64>>>, Error> {
    let session = session_at(cursor)?;
    let samples = (cursor.pos..u64::from(TICKS)).map(|raw_pos| {
        let pos = Index::new(raw_pos);
        Ok(Positioned::Item {
            pos: raw_pos,
            units: 1,
            t: Some(sample_time(pos)),
            clock_epoch: None,
            run: Run::Live,
            value: count_at(pos).get(),
        })
    });
    Ok(item_stream(stream::once(Ok(session)).chain(stream::iter(samples))))
}

/// The session a stream of positions from 0 to [TICKS] opens at `cursor`; an error for a cursor out of it.
fn session_at<Tf>(cursor: Cursor) -> Result<Positioned<u32, Tf>, Error> {
    if cursor.session != NUMBERED_SESSION || cursor.pos > u64::from(TICKS) {
        let reason = DetailOwned::text("no such position of the stream");
        return Err(Error::common(CommonErrorOwned::WrongState { reason }));
    }
    Ok(Positioned::Session(Session::new(NUMBERED_SESSION, cursor.pos)))
}

/// The count at position `pos`: one more than it.
fn count_at(pos: Index<Item, u64>) -> Fixed<Item, One, u32> {
    Fixed::new(u32::try_from(pos.get() + 1).expect("at most TICKS, a u32"))
}

/// A fake device in memory that serves [FakeNumbersApi] with its model, as a mount backend.
pub struct FakeNumbers {
    by_path: FakeNumbersLocalByPath<Served>,
    state: Arc<Written>,
}

fake_device!(FakeNumbers, FakeNumbersLocalByPath, Served, api);

impl FakeNumbers {
    /// The numbers its `written` sink got, oldest first.
    pub fn written(&self) -> Vec<u32> {
        self.state.held().clone()
    }
}

/// The fake's model, decoded once.
fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    API.get_or_init(|| {
        let mut bundle = ApiBundleOwned::from_ww_bytes_owned(&FAKE_NUMBERS_API_BUNDLE).expect("the fake's own bundle decodes");
        ww_self::generics::prepare(&mut bundle).expect("the fake's generics instantiate");
        Arc::new(bundle)
    })
    .clone()
}
