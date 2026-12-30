//! What a test loads in a slot of a [FakeBox](crate::FakeBox).

use crate::{always, held, hold, id_of, up};
use std::sync::{Arc, Mutex, OnceLock};
use sw_fake_device::{cached_api, changes};
use tokio::sync::watch;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use ww_api::mount::MountPresenceOwned;
use ww_api::prelude::*;
use ww_self::ApiBundleOwned;

ww_codegen!(crate::module::FakeCastApi, bundle = "no_docs");
ww_codegen!(crate::module::FakeToneApi, bundle = "no_docs");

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
    /// How busy it is, a number a host observes.
    property!(ro+observe load: u16);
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
    /// How busy it is, a number a host observes.
    property!(ro+observe load: u16);
}

mod local_cast {
    wire_weaver::ww_codegen!(crate::module::FakeCastApi, local_trait = "FakeCastLocal");
}
mod local_tone {
    wire_weaver::ww_codegen!(crate::module::FakeToneApi, local_trait = "FakeToneLocal");
}
use local_cast::{FakeCastLocal, FakeCastLocalByPath};
use local_tone::{FakeToneLocal, FakeToneLocalByPath};

/// What a module holds.
#[derive(Debug)]
struct ModuleState {
    /// `gain` of the first version, `tone` of the second.
    value: Mutex<u16>,
    played: Mutex<Option<u16>>,
    erased: Mutex<bool>,
    beats: watch::Sender<u32>,
    load: watch::Sender<u16>,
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

    async fn read_load(&self, _cx: &CallContext) -> Result<u16, Error> {
        Ok(*self.0.load.borrow())
    }

    async fn observe_load(&self, _cx: &CallContext) -> Result<ItemStream<u16>, Error> {
        Ok(changes(&self.0.load))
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

    async fn read_load(&self, _cx: &CallContext) -> Result<u16, Error> {
        Ok(*self.0.load.borrow())
    }

    async fn observe_load(&self, _cx: &CallContext) -> Result<ItemStream<u16>, Error> {
        Ok(changes(&self.0.load))
    }
}

/// A module a test loads in a slot of a [FakeBox](crate::FakeBox): `fake_cast` 1.0.0 serves [FakeCastApi], 2.0.0 [FakeToneApi].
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
            load: watch::Sender::new(0),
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

    /// Is `load` busy from now on.
    pub fn work(&self, load: u16) {
        self.state.load.send_replace(load);
    }

    /// The id of its item `name`, which is the item's path.
    ///
    /// # Panics
    ///
    /// When it has no such item.
    pub fn id(&self, name: &str) -> u32 {
        id_of(&self.by_path.api().expect("the module has a model"), name)
    }
}

impl ByPath for FakeModule {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.by_path.api()
    }

    // spirit-level: allow(near-duplicate-fns) each fake passes its requests to the root generated for its own API
    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.by_path.request(cx, path, op)
    }
}

impl MountBackend for FakeModule {
    fn presence(&self) -> MountPresenceOwned {
        up("fake_cast", self.major)
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        always(self.presence())
    }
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
