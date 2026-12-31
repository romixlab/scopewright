//! A fake whose API has a hash, as that of a real device has: requests to it name the API they were built for.

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use ww_api::mount::{ApiTag, MountPresenceOwned};
use ww_self::ApiBundleOwned;

/// How long the hash is, in bytes.
const HASH_LEN: usize = 8;

/// A device in front of a fake that tells a hash of its API, and keeps what reached it.
#[derive(Debug)]
pub struct Hashed<D> {
    inner: Arc<D>,
    /// Each byte of the hash.
    hash: AtomicU8,
    /// The path of each request that reached it.
    asked: Mutex<Vec<Vec<u32>>>,
}

impl<D: MountBackend> Hashed<D> {
    /// `inner`, whose API has the hash of `hash` in each byte.
    pub fn new(inner: Arc<D>, hash: u8) -> Self {
        Self { inner, hash: AtomicU8::new(hash), asked: Mutex::default() }
    }

    /// Other firmware runs from now on, whose API has the hash of `hash` in each byte: its presence says so when it is
    /// read, and tells no change.
    pub fn becomes(&self, hash: u8) {
        self.hash.store(hash, Ordering::Release);
    }

    /// The path of each request that reached it, oldest first.
    pub fn asked(&self) -> Vec<Vec<u32>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The tag of its API now.
    pub fn tag(&self) -> Option<ApiTag> {
        self.api_tag()
    }
}

impl<D: MountBackend> ByPath for Hashed<D> {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.inner.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.asked.lock().unwrap_or_else(PoisonError::into_inner).push(path.to_vec());
        self.inner.request(cx, path, op)
    }
}

impl<D: MountBackend> MountBackend for Hashed<D> {
    fn presence(&self) -> MountPresenceOwned {
        let mut presence = self.inner.presence();
        if let MountPresenceOwned::Up { hash, .. } = &mut presence {
            let bytes = vec![self.hash.load(Ordering::Acquire); HASH_LEN];
            hash.no_docs.hash.clone_from(&bytes);
            hash.with_docs.hash = bytes;
        }
        presence
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        use futures_lite::StreamExt as _;
        Box::pin(futures_lite::stream::once(Ok(self.presence())).chain(futures_lite::stream::pending()))
    }
}
