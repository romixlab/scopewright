//! A fake device with mount slots, for tests without hardware: [FakeBox], and [FakeModule], what a test loads in its slots: an
//! API in two versions, so a test puts one in, takes it out and loads the other.

mod module;

pub use module::{FakeCastApi, FakeModule, FakeToneApi};

use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use tokio::sync::watch;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ErrorKind, ItemStream, item_stream};
use wire_weaver::shrink_wrap::UNib32;
use wire_weaver::slot::{MountBackend, MountCell, SlotView};
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_api::mount::{MountNameOwned, MountPresenceOwned};
use ww_api::prelude::*;
use ww_api::ww_version::{ApiHashOwned, ApiHashPairOwned, FullVersionOwned, VersionOwned};
use ww_keyed::KeyEvent;
use ww_self::ApiBundleOwned;
use ww_si::Index;
use ww_si::units::Item;

ww_codegen!(crate::FakeBoxApi, bundle = "no_docs");

/// A device that loads modules in its slots.
#[ww_api_root]
#[effect(read)]
pub trait FakeBoxApi {
    /// How bright the box's lamp is.
    #[effect(edit)]
    property!(rw lamp: u16);
    /// A count of the box, as a test sets it.
    stream!(beats: u32);
    /// The slot of the hub.
    mount!(hub);
    /// More slots, by name.
    mounts!(ext);
}

mod local_box {
    wire_weaver::ww_codegen!(crate::FakeBoxApi, local_trait = "FakeBoxLocal");
}
use local_box::{FakeBoxLocal, FakeBoxLocalByPath};

/// The names of the slots of [FakeBoxApi]'s `ext`, in index order.
pub const EXT_NAMES: [&str; 2] = ["left", "right"];

/// What the box holds.
#[derive(Debug)]
struct BoxState {
    hub: Arc<MountCell>,
    ext: [Arc<MountCell>; EXT_NAMES.len()],
    lamp: Mutex<u16>,
    beats: watch::Sender<u32>,
}

impl Default for BoxState {
    fn default() -> Self {
        Self {
            hub: Arc::default(),
            ext: Default::default(),
            lamp: Mutex::new(0),
            beats: watch::Sender::new(0),
        }
    }
}

/// The state as the generated root serves it.
struct ServedBox(Arc<BoxState>);

impl ServedBox {
    fn ext_at(&self, index: Index<Item, u32>) -> Result<&Arc<MountCell>, Error> {
        let mut slots = self.0.ext.iter().zip(0..);
        slots
            .find_map(|(slot, at)| (at == index.get()).then_some(slot))
            .ok_or_else(|| Error::from_kind(ErrorKind::BadIndex))
    }
}

fn mount_name(name: &str) -> MountNameOwned {
    MountNameOwned(MaxLen::new(name.to_owned()).expect("short"))
}

impl FakeBoxLocal for ServedBox {
    async fn read_lamp(&self, _cx: &CallContext) -> Result<u16, Error> {
        Ok(held(&self.0.lamp))
    }

    async fn write_lamp(&self, _cx: &CallContext, lamp: u16) -> Result<(), Error> {
        hold(&self.0.lamp, lamp);
        Ok(())
    }

    async fn beats(&self, _cx: &CallContext) -> Result<ItemStream<u32>, Error> {
        Ok(changes(&self.0.beats))
    }

    async fn hub(&self, _cx: &CallContext) -> Result<SlotView<'_>, Error> {
        Ok(SlotView::new(self.0.hub.clone()))
    }

    async fn ext(&self, _cx: &CallContext, index: u32) -> Result<SlotView<'_>, Error> {
        Ok(SlotView::new(self.ext_at(Index::new(index))?.clone()))
    }

    async fn ext_valid_indices(&self, _cx: &CallContext) -> Result<ValidIndicesOwned, Error> {
        Ok(ValidIndicesOwned::List(EXT_NAMES.iter().zip(0..).map(|(_, index)| UNib32(index)).collect()))
    }

    async fn ext_index_of(&self, _cx: &CallContext, key: MountNameOwned) -> Result<Option<u32>, Error> {
        Ok(EXT_NAMES.iter().zip(0..).find_map(|(name, index)| (*name == key.0.as_str()).then_some(index)))
    }

    async fn ext_key(&self, _cx: &CallContext, index: u32) -> Result<MountNameOwned, Error> {
        let mut names = EXT_NAMES.iter().zip(0..);
        let name = names.find_map(|(name, at)| (at == index).then_some(*name));
        Ok(mount_name(name.ok_or_else(|| Error::from_kind(ErrorKind::BadIndex))?))
    }

    async fn ext_keys(&self, _cx: &CallContext) -> Result<ItemStream<KeyEvent<u32, MountNameOwned>>, Error> {
        let names = EXT_NAMES.iter().zip(0..);
        let added = names.map(|(name, index)| Ok(KeyEvent::Added { index, key: mount_name(name) }));
        Ok(item_stream(futures_lite::stream::iter(added)))
    }
}

/// A fake device in memory that serves [FakeBoxApi] with its model, as a mount backend; its slots start empty.
pub struct FakeBox {
    by_path: FakeBoxLocalByPath<ServedBox>,
    state: Arc<BoxState>,
}

impl Default for FakeBox {
    fn default() -> Self {
        Self::new()
    }
}

impl ByPath for FakeBox {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.by_path.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.by_path.request(cx, path, op)
    }
}

impl MountBackend for FakeBox {
    fn presence(&self) -> MountPresenceOwned {
        up("fake_box", 1)
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        always(self.presence())
    }
}

impl FakeBox {
    /// A box as it starts: its slots are empty.
    pub fn new() -> Self {
        Self::with_model(|_| ())
    }

    /// A box that serves its model as `edit` leaves it: a test gives it slots the codegen would not write.
    pub fn with_model(edit: impl FnOnce(&mut ApiBundleOwned)) -> Self {
        let mut model = ApiBundleOwned::clone(&box_api());
        edit(&mut model);
        let state = Arc::new(BoxState::default());
        let by_path = FakeBoxLocalByPath::new(ServedBox(state.clone())).with_api(Arc::new(model));
        Self { by_path, state }
    }

    /// The slot `hub`, for a test to fill.
    pub fn hub(&self) -> &Arc<MountCell> {
        &self.state.hub
    }

    /// The slots of `ext`, by [EXT_NAMES].
    pub fn ext(&self) -> &[Arc<MountCell>; EXT_NAMES.len()] {
        &self.state.ext
    }

    /// Each slot with its path, as a hub in memory takes them.
    pub fn slots(&self) -> Vec<(Vec<u32>, Arc<dyn MountBackend>)> {
        let model = box_api();
        let id = |name| id_of(&model, name);
        let hub: Arc<dyn MountBackend> = self.state.hub.clone();
        let ext = self.state.ext.iter().zip(0..).map(|(cell, index)| {
            let cell: Arc<dyn MountBackend> = cell.clone();
            (vec![id("ext"), index], cell)
        });
        core::iter::once((vec![id("hub")], hub)).chain(ext).collect()
    }

    /// The lamp, as written last.
    pub fn lamp(&self) -> u16 {
        held(&self.state.lamp)
    }

    /// Counts `beats` from now on.
    pub fn beat(&self, beats: u32) {
        self.state.beats.send_replace(beats);
    }
}

/// The presence of `krate` in version `major`.0.0, which is also each byte of its hash.
fn up(krate: &str, major: u8) -> MountPresenceOwned {
    let hash = || ApiHashOwned { hash: vec![major; 8] };
    MountPresenceOwned::Up {
        api: FullVersionOwned::new(krate.to_owned(), VersionOwned::new(major.into(), 0, 0)),
        hash: ApiHashPairOwned { no_docs: hash(), with_docs: hash() },
        wire: None,
    }
}

/// `presence`, then no change: the slot it is in tells when it goes.
fn always(presence: MountPresenceOwned) -> ItemStream<MountPresenceOwned> {
    use futures_lite::StreamExt as _;
    Box::pin(futures_lite::stream::once(Ok(presence)).chain(futures_lite::stream::pending()))
}

/// The value `value` holds now, then each new one, until the fake is gone.
fn changes<T: Clone + Send + Sync + 'static>(value: &watch::Sender<T>) -> ItemStream<T> {
    let from = (value.subscribe(), true);
    item_stream(futures_lite::stream::unfold(from, |(mut values, first)| async move {
        if !first {
            values.changed().await.ok()?;
        }
        let value = values.borrow_and_update().clone();
        Some((Ok(value), (values, false)))
    }))
}

/// The value `cell` holds; each is set in one step, so one poisoned by a panic is whole.
fn held<T: Copy>(cell: &Mutex<T>) -> T {
    *cell.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets `cell` to `value`, as [held] reads it.
fn hold<T>(cell: &Mutex<T>, value: T) {
    *cell.lock().unwrap_or_else(PoisonError::into_inner) = value;
}

/// A model decoded from `bytes` once and cached in `once`, with its generics instantiated.
fn cached_api(once: &'static OnceLock<Arc<ApiBundleOwned>>, bytes: &'static [u8]) -> Arc<ApiBundleOwned> {
    once.get_or_init(|| {
        let mut bundle = ApiBundleOwned::from_ww_bytes_owned(bytes).expect("the fake's own bundle decodes");
        ww_self::generics::prepare(&mut bundle).expect("the fake's generics instantiate");
        Arc::new(bundle)
    })
    .clone()
}

/// The id of the item `name` at the root of `model`.
fn id_of(model: &ApiBundleOwned, name: &str) -> u32 {
    model.root.items.iter().find(|item| item.ident == name).expect("the fake has the item").id.0
}

/// The box's model, decoded once.
fn box_api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    cached_api(&API, &FAKE_BOX_API_BUNDLE)
}
