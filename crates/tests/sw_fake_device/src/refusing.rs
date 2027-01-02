//! A fake that is there and opens no stream, as a device that needs longer after a plug, or that lacks a part.

use std::sync::{Arc, Mutex, PoisonError};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;

/// A device in front of a fake that refuses to open streams until it is told to [allow](Self::allow) them.
#[derive(Debug)]
pub struct Refusing<D> {
    inner: Arc<D>,
    /// Why it opens no stream; `None` once it does.
    why: Mutex<Option<String>>,
}

impl<D: MountBackend> Refusing<D> {
    /// `inner`, which opens no stream because of `why`.
    pub fn new(inner: Arc<D>, why: &str) -> Self {
        Self { inner, why: Mutex::new(Some(why.to_owned())) }
    }

    /// Streams open from now on.
    pub fn allow(&self) {
        *self.why.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl<D: MountBackend> ByPath for Refusing<D> {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.inner.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let why = self.why.lock().unwrap_or_else(PoisonError::into_inner).clone();
        match why {
            Some(why) if matches!(op, PathOp::Open(_)) => Box::pin(core::future::ready(Err(Error::unavailable(why)))),
            _ => self.inner.request(cx, path, op),
        }
    }
}

impl<D: MountBackend> MountBackend for Refusing<D> {
    fn presence(&self) -> MountPresenceOwned {
        self.inner.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.inner.presence_changes()
    }
}
