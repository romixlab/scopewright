//! [FakeNumbers]: a second fake device, with a counted stream that resumes and a sink that keeps what it gets.

use crate::TICKS;
use crate::feed::room;
use futures_lite::{StreamExt as _, stream};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ItemSource, ItemStream, item_stream, next_item};
use wire_weaver::stream::{Cursor, Positioned, Session};
use ww_api::prelude::*;
use ww_api::ww_error::{CommonErrorOwned, DetailOwned};
use ww_self::ApiBundleOwned;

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
}

mod local {
    wire_weaver::ww_codegen!(crate::numbers::FakeNumbersApi, local_trait = "FakeNumbersLocal");
}
use local::{FakeNumbersLocal, FakeNumbersLocalByPath};

/// The session of `numbered`'s positions: the fake never restarts, so it has one.
pub const NUMBERED_SESSION: u32 = 1;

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
    if cursor.session != NUMBERED_SESSION || cursor.pos > u64::from(TICKS) {
        let reason = DetailOwned::text("no such position of `numbered`");
        return Err(Error::common(CommonErrorOwned::WrongState { reason }));
    }
    let session = Positioned::Session(Session::new(NUMBERED_SESSION, cursor.pos));
    let counts = (cursor.pos..u64::from(TICKS)).map(|pos| {
        let count = u32::try_from(pos + 1).expect("at most TICKS, a u32");
        Ok(Positioned::item(pos, count))
    });
    Ok(item_stream(stream::once(Ok(session)).chain(stream::iter(counts))))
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
        let bundle = ApiBundleOwned::from_ww_bytes_owned(&FAKE_NUMBERS_API_BUNDLE).expect("the fake's own bundle decodes");
        Arc::new(bundle)
    })
    .clone()
}
