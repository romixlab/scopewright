//! What the person set of each sound card, remembered over the port's life (REC-22): how it is set up on the hardware and
//! whether its recordings share it (REC-23). A card starts with what was kept of it, and every change is told.

use super::{MODE_ITEM, SETUP_ITEM};
use crate::lock::locked;
use eventfull_audio_in::{AudioInput, AudioInputServer, Mode, SetupOwned};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;

/// Hears an endpoint's id and what was set of it.
type SettingTold<T> = Box<dyn Fn(&str, &T) + Send + Sync>;

/// One setting of each card, by endpoint id.
pub(super) struct PerCard<T> {
    cards: Mutex<BTreeMap<String, T>>,
    told: SettingTold<T>,
}

impl<T: Clone + Default + PartialEq> Default for PerCard<T> {
    /// Nothing remembered, and nobody told.
    fn default() -> Self {
        Self::new(BTreeMap::new(), Box::new(|_, _| {}))
    }
}

impl<T: Clone + Default + PartialEq> PerCard<T> {
    /// `cards` by endpoint id; `told` hears each change.
    pub(super) fn new(cards: BTreeMap<String, T>, told: SettingTold<T>) -> Self {
        Self { cards: Mutex::new(cards), told }
    }

    /// What is kept of endpoint `id`.
    pub(super) fn of(&self, id: &str) -> Option<T> {
        locked(&self.cards).get(id).cloned()
    }

    /// Endpoint `id` is set to `value`; told when it was not before.
    pub(super) fn keep(&self, id: &str, value: T) {
        let before = locked(&self.cards).insert(id.to_owned(), value.clone());
        // told without the lock: the teller may ask the port
        if before.unwrap_or_default() != value {
            (self.told)(id, &value);
        }
    }
}

/// The server of a card as a role mounts it: it keeps what a client writes as the set-up and the mode.
pub(super) struct Mounted<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    pub(super) server: Arc<AudioInputServer<I>>,
    pub(super) set_ups: Arc<PerCard<SetupOwned>>,
    pub(super) modes: Arc<PerCard<Mode>>,
}

impl<I> ByPath for Mounted<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.server.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        let is_write = matches!(op.innermost(), PathOp::Write(_));
        Box::pin(async move {
            let answer = self.server.request(cx, path, op).await?;
            if is_write && path == [SETUP_ITEM] {
                self.set_ups.keep(self.server.id(), self.server.setup());
            }
            if is_write && path == [MODE_ITEM] {
                self.modes.keep(self.server.id(), self.server.mode());
            }
            Ok(answer)
        })
    }
}

impl<I> MountBackend for Mounted<I>
where
    I: AudioInput<Stream: Send> + Send + Sync + 'static,
    I::Stream: Send + 'static,
{
    fn presence(&self) -> MountPresenceOwned {
        self.server.presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        self.server.presence_changes()
    }
}
