//! How the person set each sound card up on the hardware, remembered over the port's life (REC-22): a card starts with
//! what was kept of it, and every change a client writes is told.

use super::SETUP_ITEM;
use crate::lock::locked;
use eventfull_audio_in::{AudioInput, AudioInputServer, SetupOwned};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;

/// Hears an endpoint's id and its new set-up.
type SetUpTold = Box<dyn Fn(&str, &SetupOwned) + Send + Sync>;

/// The set-up of each card, by endpoint id.
pub(super) struct SetUps {
    cards: Mutex<BTreeMap<String, SetupOwned>>,
    told: SetUpTold,
}

impl Default for SetUps {
    /// Nothing remembered, and nobody told.
    fn default() -> Self {
        Self::new(BTreeMap::new(), Box::new(|_, _| {}))
    }
}

impl SetUps {
    /// `cards` by endpoint id; `told` hears each change.
    pub(super) fn new(cards: BTreeMap<String, SetupOwned>, told: SetUpTold) -> Self {
        Self { cards: Mutex::new(cards), told }
    }

    /// The set-up kept of endpoint `id`.
    pub(super) fn of(&self, id: &str) -> Option<SetupOwned> {
        locked(&self.cards).get(id).cloned()
    }

    /// Endpoint `id` is set up as `setup`; told when it was not before.
    fn keep(&self, id: &str, setup: SetupOwned) {
        let before = locked(&self.cards).insert(id.to_owned(), setup.clone());
        // told without the lock: the teller may ask the port
        if before.unwrap_or_default() != setup {
            (self.told)(id, &setup);
        }
    }
}

/// The server of a card as a role mounts it: it keeps what a client writes as the set-up.
pub(super) struct Mounted<I: AudioInput<Stream: Send> + Send + Sync + 'static> {
    pub(super) server: Arc<AudioInputServer<I>>,
    pub(super) set_ups: Arc<SetUps>,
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
        let sets_up = matches!(op, PathOp::Write(_)) && path == [SETUP_ITEM];
        Box::pin(async move {
            let answer = self.server.request(cx, path, op).await?;
            if sets_up {
                self.set_ups.keep(self.server.id(), self.server.setup());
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
