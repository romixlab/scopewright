//! [FakeBox]: a fifth fake device, with mount slots, and [FakeModule], what it loads in them: an API in two versions, so a
//! test puts one in, takes it out and loads the other.

use crate::meter::changes;
use crate::{cached_api, held, hold};
use std::sync::{Arc, Mutex, OnceLock};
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

ww_codegen!(crate::slots::FakeBoxApi, bundle = "no_docs");
ww_codegen!(crate::slots::FakeCastApi, bundle = "no_docs");
ww_codegen!(crate::slots::FakeToneApi, bundle = "no_docs");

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

/// The first version of the module.
#[ww_api_root]
#[effect(read)]
pub trait FakeCastApi {
    /// How loud it plays.
    #[effect(edit)]
    property!(rw gain: u16);
    /// A count of the module, as a test sets it.
    stream!(beats: u32);
    /// Plays the title `title` and answers its number.
    #[effect(edit)]
    fn play(title: u16) -> u16;
    /// Forgets what it knows.
    #[effect(destructive)]
    fn erase();
}

/// The second version of the module: `tone` has the id `gain` had, so a write meant for the first would fit it.
#[ww_api_root]
#[effect(read)]
pub trait FakeToneApi {
    /// How high it plays.
    #[effect(edit)]
    property!(rw tone: u16);
    /// A count of the module, as a test sets it.
    stream!(beats: u32);
    /// Plays nothing any more.
    #[effect(edit)]
    fn mute();
    /// Forgets what it knows, at the id `erase` had in the first version.
    #[effect(destructive)]
    fn wipe();
}

mod local_box {
    wire_weaver::ww_codegen!(crate::slots::FakeBoxApi, local_trait = "FakeBoxLocal");
}
mod local_cast {
    wire_weaver::ww_codegen!(crate::slots::FakeCastApi, local_trait = "FakeCastLocal");
}
mod local_tone {
    wire_weaver::ww_codegen!(crate::slots::FakeToneApi, local_trait = "FakeToneLocal");
}
use local_box::{FakeBoxLocal, FakeBoxLocalByPath};
use local_cast::{FakeCastLocal, FakeCastLocalByPath};
use local_tone::{FakeToneLocal, FakeToneLocalByPath};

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
    fn ext_at(&self, index: u32) -> Result<&Arc<MountCell>, Error> {
        let mut slots = self.0.ext.iter().zip(0..);
        slots
            .find_map(|(slot, at)| (at == index).then_some(slot))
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
        Ok(SlotView::new(self.ext_at(index)?.clone()))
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

fake_device!(FakeBox, FakeBoxLocalByPath, ServedBox, box_api);

impl FakeBox {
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

/// What a module holds.
#[derive(Debug)]
struct ModuleState {
    /// `gain` of the first version, `tone` of the second.
    value: Mutex<u16>,
    played: Mutex<Option<u16>>,
    erased: Mutex<bool>,
    beats: watch::Sender<u32>,
}

/// The state as the generated root of the first version serves it.
struct ServedCast(Arc<ModuleState>);

impl FakeCastLocal for ServedCast {
    async fn read_gain(&self, _cx: &CallContext) -> Result<u16, Error> {
        Ok(held(&self.0.value))
    }

    async fn write_gain(&self, _cx: &CallContext, gain: u16) -> Result<(), Error> {
        hold(&self.0.value, gain);
        Ok(())
    }

    async fn beats(&self, _cx: &CallContext) -> Result<ItemStream<u32>, Error> {
        Ok(changes(&self.0.beats))
    }

    async fn play(&self, _cx: &CallContext, title: u16) -> Result<u16, Error> {
        hold(&self.0.played, Some(title));
        Ok(title)
    }

    async fn erase(&self, _cx: &CallContext) -> Result<(), Error> {
        hold(&self.0.erased, true);
        Ok(())
    }
}

/// The state as the generated root of the second version serves it.
struct ServedTone(Arc<ModuleState>);

impl FakeToneLocal for ServedTone {
    async fn read_tone(&self, _cx: &CallContext) -> Result<u16, Error> {
        Ok(held(&self.0.value))
    }

    async fn write_tone(&self, _cx: &CallContext, tone: u16) -> Result<(), Error> {
        hold(&self.0.value, tone);
        Ok(())
    }

    async fn beats(&self, _cx: &CallContext) -> Result<ItemStream<u32>, Error> {
        Ok(changes(&self.0.beats))
    }

    async fn mute(&self, _cx: &CallContext) -> Result<(), Error> {
        hold(&self.0.played, None);
        Ok(())
    }

    async fn wipe(&self, _cx: &CallContext) -> Result<(), Error> {
        hold(&self.0.erased, true);
        Ok(())
    }
}

/// A module a test loads in a slot of a [FakeBox]: `fake_cast` 1.0.0 serves [FakeCastApi], 2.0.0 [FakeToneApi].
pub struct FakeModule {
    by_path: Arc<dyn ByPath>,
    state: Arc<ModuleState>,
    /// Its version's first number, also each byte of its hash.
    major: u8,
}

impl FakeModule {
    /// The first version, `fake_cast 1.0.0`.
    pub fn cast() -> Arc<Self> {
        Self::made(1, |state| Arc::new(FakeCastLocalByPath::new(ServedCast(state)).with_api(cast_api())))
    }

    /// The second version, `fake_cast 2.0.0`.
    pub fn tone() -> Arc<Self> {
        Self::made(2, |state| Arc::new(FakeToneLocalByPath::new(ServedTone(state)).with_api(tone_api())))
    }

    fn made(major: u8, serve: impl FnOnce(Arc<ModuleState>) -> Arc<dyn ByPath>) -> Arc<Self> {
        let state = Arc::new(ModuleState {
            value: Mutex::new(0),
            played: Mutex::new(None),
            erased: Mutex::new(false),
            beats: watch::Sender::new(0),
        });
        Arc::new(Self { by_path: serve(state.clone()), state, major })
    }

    /// `gain` of the first version or `tone` of the second, as written last.
    pub fn value(&self) -> u16 {
        held(&self.state.value)
    }

    /// The title it played last.
    pub fn played(&self) -> Option<u16> {
        held(&self.state.played)
    }

    /// Whether `erase` of the first version or `wipe` of the second ran.
    pub fn is_erased(&self) -> bool {
        held(&self.state.erased)
    }

    /// Counts `beats` from now on.
    pub fn beat(&self, beats: u32) {
        self.state.beats.send_replace(beats);
    }

    /// The id of its item `name`, which is the item's path.
    pub fn id(&self, name: &str) -> u32 {
        id_of(&self.by_path.api().expect("the module has a model"), name)
    }

    fn up(&self) -> MountPresenceOwned {
        let hash = || ApiHashOwned { hash: vec![self.major; 8] };
        MountPresenceOwned::Up {
            api: FullVersionOwned::new("fake_cast".to_owned(), VersionOwned::new(self.major.into(), 0, 0)),
            hash: ApiHashPairOwned { no_docs: hash(), with_docs: hash() },
            wire: None,
        }
    }
}

impl ByPath for FakeModule {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.by_path.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.by_path.request(cx, path, op)
    }
}

impl MountBackend for FakeModule {
    fn presence(&self) -> MountPresenceOwned {
        self.up()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        use futures_lite::StreamExt as _;
        // The slot it is in tells when it goes.
        Box::pin(futures_lite::stream::once(Ok(self.up())).chain(futures_lite::stream::pending()))
    }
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

/// The model of the first version of the module, decoded once.
fn cast_api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    cached_api(&API, &FAKE_CAST_API_BUNDLE)
}

/// The model of the second version of the module, decoded once.
fn tone_api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    cached_api(&API, &FAKE_TONE_API_BUNDLE)
}
