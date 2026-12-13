//! A fake device in memory that serves the Portwright interface with a fixed clock, for tests without hardware.
//!
//! [FakePortwrightApi] is the part of Portwright's API the tests need, with the effects Portwright is to declare
//! (command-api.md section 3): `plug.vbus_cycle` actuates, the rest reads. [FakePortwright] serves it in memory and
//! mounts as a [MountBackend], so a test reaches it as `devices.pw0.plug.vbus_cycle`, through the gate. Its plug
//! ([FakePlug]) and its UARTs ([FakeUart]) stream what a test feeds them.

mod feed;
mod plug;
mod uart;

use futures_lite::{StreamExt, stream};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ErrorKind, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::{CallContext, Principal, ValidIndicesOwned};
use ww_api::mount::MountPresenceOwned;
use ww_api::prelude::*;
use ww_api::ww_version::{ApiHashOwned, ApiHashPairOwned, FullVersionOwned, VersionOwned};
use ww_self::ApiBundleOwned;
use ww_si::prefix::Milli;
use ww_si::units::{Ampere, Volt};
use ww_si::{Fixed, Millis, Timed};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_items as _;

ww_codegen!(crate::FakePortwrightApi, bundle = "no_docs");

/// The part of Portwright's API the tests drive.
#[ww_api_root]
#[effect(read)]
pub trait FakePortwrightApi {
    /// The USB plug.
    ww_impl!(plug: PlugApi);
    /// The UARTs.
    ww_impl!(uart[]: UartApi);
}

/// The USB plug's power.
#[ww_trait(local = "Plug")]
#[effect(read)]
pub trait PlugApi {
    /// Turns VBUS off for `off`, then on again; answers whether VBUS is on after.
    #[effect(actuate)]
    fn vbus_cycle(off: Millis<u32>) -> bool;
    /// Whether VBUS is on.
    property!(ro vbus: bool);
    /// The current drawn from VBUS.
    #[track(series)]
    stream!(current: Fixed<Ampere, Milli, i32>);
    /// What the port is in, sent at each change.
    #[track(state)]
    stream!(port: PortState);
}

/// What a USB port is in.
#[derive_shrink_wrap(borrowed, owned, derive(Clone, Copy, Debug, PartialEq, Eq), ww_repr = u4)]
pub enum PortState {
    /// Nothing is plugged in.
    Detached,
    /// A sink is plugged in and supplied.
    Attached {
        /// The voltage agreed on.
        contract: Fixed<Volt, Milli, u32>,
    },
}

/// One UART.
#[ww_trait(local = "Uart")]
#[effect(read)]
pub trait UartApi {
    /// The chunks received.
    stream!(received: Received<'i>);
    /// The line's level at each change, by the device's clock.
    stream!(level: Timed<bool>);
    /// Every byte received, each with its position, so none is lost unseen.
    #[counted]
    stream!(bytes: u8);
}

/// A chunk of bytes a UART received.
#[derive_shrink_wrap(owned, derive(Clone, Debug, PartialEq, Eq))]
pub struct Received<'i> {
    /// Its number, counted from the device's start.
    pub number: u32,
    /// Its text.
    pub text: &'i str,
}

/// `FakePortwright`, the root as a local trait, and `Plug`.
mod local {
    wire_weaver::ww_codegen!(crate::FakePortwrightApi, local_trait = "FakePortwrightLocal");
}
pub use feed::FED_MAX;
use local::{FakePortwrightLocal, FakePortwrightLocalByPath};
pub use plug::FakePlug;
pub use uart::{FakeUart, UARTS};

/// One power cycle the fake ran.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cycle {
    /// How long VBUS was off.
    pub off: Millis<u32>,
    /// Who the call ran for: the person who approved it, as the gate named them.
    pub principal: Option<Principal>,
}

/// Most power cycles the fake runs; one more is refused.
// spirit-level: allow(exact-units-plain-number) a bound on a list's length, compared with Vec::len
pub const CYCLES_MAX: usize = 64;

/// The power cycles the fake ran, oldest first.
#[derive(Debug, Default)]
struct Cycles(Mutex<Vec<Cycle>>);

impl Cycles {
    /// The cycles; a panic while another holder had them poisoned them, and this one panics too.
    fn held(&self) -> MutexGuard<'_, Vec<Cycle>> {
        self.0.lock().expect("a panic while the cycles were held poisoned them")
    }

    /// Turns VBUS off for `off`, for the caller `cx` names; answers whether VBUS is on after.
    fn run(&self, cx: &CallContext, off: Millis<u32>) -> Result<bool, Error> {
        let mut cycles = self.held();
        if cycles.len() >= CYCLES_MAX {
            return Err(Error::unavailable(format!("the fake runs at most {CYCLES_MAX} power cycles")));
        }
        cycles.push(Cycle { off, principal: cx.principal });
        Ok(true)
    }
}

/// The fake's state: the plug with the cycles it ran, and the UARTs.
#[derive(Debug, Default)]
struct State {
    plug: FakePlug,
    uarts: [FakeUart; UARTS],
}

/// The state as the generated root serves it, shared with [FakePortwright] that reads it back.
struct Served(Arc<State>);

impl FakePortwrightLocal for Served {
    type Plug<'a> = &'a FakePlug;

    fn plug(&self) -> &FakePlug {
        &self.0.plug
    }

    type Uart<'a> = &'a FakeUart;

    fn uart(&self, index: u32) -> Result<&FakeUart, Error> {
        self.0.uarts.get(index as usize).ok_or_else(|| ErrorKind::BadIndex.into())
    }

    async fn uart_valid_indices(&self, _cx: &CallContext) -> Result<ValidIndicesOwned, Error> {
        Ok(ValidIndicesOwned::List((0..UARTS as u32).map(UNib32).collect()))
    }
}

/// A fake Portwright in memory: a mount backend that serves [FakePortwrightApi] with its model.
pub struct FakePortwright {
    by_path: FakePortwrightLocalByPath<Served>,
    state: Arc<State>,
}

impl FakePortwright {
    /// A fake that ran no cycle yet.
    pub fn new() -> Self {
        let state = Arc::new(State::default());
        let by_path = FakePortwrightLocalByPath::new(Served(state.clone())).with_api(api());
        Self { by_path, state }
    }

    /// The power cycles it ran, oldest first, at most [CYCLES_MAX].
    pub fn cycles(&self) -> Vec<Cycle> {
        self.state.plug.cycles.held().clone()
    }

    /// Its plug.
    pub fn plug(&self) -> &FakePlug {
        &self.state.plug
    }

    /// Its UARTs, as `uart[0]`, `uart[1]`.
    pub fn uarts(&self) -> &[FakeUart; UARTS] {
        &self.state.uarts
    }
}

impl Default for FakePortwright {
    fn default() -> Self {
        Self::new()
    }
}

impl ByPath for FakePortwright {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.by_path.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        self.by_path.request(cx, path, op)
    }
}

impl MountBackend for FakePortwright {
    fn presence(&self) -> MountPresenceOwned {
        up()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        // Present from the start and never gone: the presence, then no change.
        Box::pin(stream::once(Ok(up())).chain(stream::pending()))
    }
}

/// The path of `plug.vbus_cycle` in [FakePortwrightApi], by item ids.
pub fn vbus_cycle_path() -> [u32; 2] {
    [0, 0]
}

/// The path of `plug.vbus` in [FakePortwrightApi], by item ids.
pub fn vbus_path() -> [u32; 2] {
    [0, 1]
}

/// The bytes of `vbus_cycle`'s arguments.
///
/// # Errors
///
/// When they don't serialize, which they always do.
pub fn vbus_cycle_args(off: Millis<u32>) -> Result<Vec<u8>, ShrinkWrapError> {
    let mut buf = [0u8; 16];
    let mut wr = BufWriter::new(&mut buf);
    off.ser_shrink_wrap(&mut wr)?;
    Ok(wr.finish_and_take()?.to_vec())
}

/// The fake's model, decoded once.
fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    API.get_or_init(|| {
        let mut bundle = ApiBundleOwned::from_ww_bytes_owned(&FAKE_PORTWRIGHT_API_BUNDLE).expect("the fake's own bundle decodes");
        ww_self::generics::prepare(&mut bundle).expect("the fake's generics instantiate");
        Arc::new(bundle)
    })
    .clone()
}

fn up() -> MountPresenceOwned {
    let version = |v: &str| v.parse().unwrap_or(0);
    let empty = || ApiHashOwned { hash: Vec::new() };
    MountPresenceOwned::Up {
        api: FullVersionOwned::new(
            env!("CARGO_PKG_NAME").to_owned(),
            VersionOwned::new(
                version(env!("CARGO_PKG_VERSION_MAJOR")),
                version(env!("CARGO_PKG_VERSION_MINOR")),
                version(env!("CARGO_PKG_VERSION_PATCH")),
            ),
        ),
        hash: ApiHashPairOwned { no_docs: empty(), with_docs: empty() },
        wire: None,
    }
}
