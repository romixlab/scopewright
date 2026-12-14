//! A fake device in memory that serves the Portwright interface with a fixed clock, for tests without hardware.
//!
//! [FakePortwrightApi] is the part of Portwright's API the tests need, with the effects Portwright is to declare
//! (command-api.md section 3): `plug.vbus_cycle` actuates, `set_mode` and the banks' properties edit, the rest
//! reads. Its banks, `ticks` stream and `set_mode` give the generic device view (DEV-5) every kind of item.
//! [FakePortwright] serves it in memory and mounts as a [MountBackend], so a test reaches it as
//! `devices.pw0.plug.vbus_cycle`, through the gate. Its plug ([FakePlug]) and its consoles ([FakeConsole]) stream what a
//! test feeds them. Its I2C buses ([FakeI2c]) serve `ww_i2c::I2c` with the register chips a test puts on them. Its UARTs
//! ([FakeUart]) serve `ww_uart::Uart`: they keep their line settings and what was sent.

mod console;
mod feed;
mod i2c;
mod plug;
mod uart;

use futures_lite::{StreamExt, stream};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, CallError, Error, ErrorKind, ItemStream, item_stream};
use wire_weaver::shrink_wrap::UNib32;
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
    /// The GPIO banks, by index.
    ww_impl!(bank[]: BankApi);
    /// A count from 1 up to [TICKS], then the stream ends.
    stream!(ticks: u32);
    /// Sets the plug's mode, with a current limit when given; refuses a limit of 0.
    #[effect(edit)]
    fn set_mode(mode: Mode, limit: Option<u16>) -> Result<Mode, FakeError>;
    /// The consoles: text, a line level and bytes, as a test feeds them.
    ww_impl!(console[]: ConsoleApi);
    /// The I2C buses.
    ww_impl!(i2c[]: ww_i2c::I2c);
    /// The UARTs.
    ww_impl!(uart[]: ww_uart::Uart);
}

/// A bank of GPIO pins.
#[ww_trait(local = "Bank")]
#[effect(read)]
pub trait BankApi {
    /// Whether the bank's pins drive their level.
    #[effect(edit)]
    property!(rw enabled: bool);
    /// The threshold of the bank's inputs.
    #[effect(edit)]
    property!(rw threshold: u16);
}

/// What the plug does.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum Mode {
    /// It passes nothing.
    Off,
    /// It passes power only.
    Power,
    /// It passes power and data.
    Data,
}

/// Why the fake refused a call.
#[derive_shrink_wrap(borrowed, owned, derive(Debug, PartialEq, Eq), ww_repr = u4)]
pub enum FakeError {
    /// A current limit of 0.
    ZeroLimit,
}

ww_api::api_error!(FakeError);

impl core::fmt::Display for FakeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            FakeError::ZeroLimit => write!(f, "a current limit of 0"),
            FakeError::Unknown(n) => write!(f, "unknown error {n}"),
        }
    }
}

impl core::error::Error for FakeError {}

/// How many GPIO banks the fake has.
pub(crate) const BANKS: u32 = 2;

/// The last count of `ticks`.
// spirit-level: allow(exact-units-plain-number) the last value the ticks stream sends, an item of type u32 on the wire
pub const TICKS: u32 = 3;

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

/// One console.
#[ww_trait(local = "Console")]
#[effect(read)]
pub trait ConsoleApi {
    /// The chunks received.
    stream!(received: Received<'i>);
    /// The line's level at each change, by the device's clock.
    stream!(level: Timed<bool>);
    /// Every byte received, each with its position, so none is lost unseen.
    #[counted]
    stream!(bytes: u8);
}

/// A chunk of text a console received.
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
pub use console::{CONSOLES, FakeConsole};
pub use feed::FED_MAX;
pub use i2c::{CHIPS_MAX, FakeI2c, I2CS};
use local::{Bank, FakePortwrightLocal, FakePortwrightLocalByPath};
pub use plug::FakePlug;
pub use uart::{BREAKS_MAX, FakeUart, SENT_MAX, UARTS};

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
    fn held(&self) -> MutexGuard<'_, Vec<Cycle>> {
        locked(&self.0)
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

/// The fake's state: the plug with the cycles it ran, the UARTs, the banks and the mode.
#[derive(Debug)]
struct State {
    plug: FakePlug,
    consoles: [FakeConsole; CONSOLES],
    i2cs: [FakeI2c; I2CS],
    uarts: [FakeUart; UARTS],
    banks: Vec<BankCell>,
    mode: Mutex<Mode>,
}

impl Default for State {
    fn default() -> Self {
        let banks = (0..BANKS).map(|_| BankCell::default()).collect();
        Self {
            plug: FakePlug::default(),
            consoles: Default::default(),
            i2cs: Default::default(),
            uarts: Default::default(),
            banks,
            mode: Mutex::new(Mode::Off),
        }
    }
}

/// A bank's state: off, with a threshold of 0.
#[derive(Debug, Default)]
struct BankCell {
    enabled: Mutex<bool>,
    threshold: Mutex<u16>,
}

/// What `mutex` guards; a panic while another holder had it poisoned it, and this one panics too.
fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().expect("a panic while the fake's state was held poisoned it")
}

/// The value `cell` holds. A panic while another holder had it leaves a whole value, since each is set in one step,
/// so a poisoned cell is read as it is.
fn held<T: Copy>(cell: &Mutex<T>) -> T {
    *cell.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Sets `cell` to `value`, poisoned or not, as [held] reads it.
fn hold<T>(cell: &Mutex<T>, value: T) {
    *cell.lock().unwrap_or_else(PoisonError::into_inner) = value;
}

impl Bank for &BankCell {
    async fn read_enabled(&self, _cx: &CallContext) -> Result<bool, Error> {
        Ok(held(&self.enabled))
    }

    async fn write_enabled(&self, _cx: &CallContext, enabled: bool) -> Result<(), Error> {
        hold(&self.enabled, enabled);
        Ok(())
    }

    async fn read_threshold(&self, _cx: &CallContext) -> Result<u16, Error> {
        Ok(held(&self.threshold))
    }

    async fn write_threshold(&self, _cx: &CallContext, threshold: u16) -> Result<(), Error> {
        hold(&self.threshold, threshold);
        Ok(())
    }
}

/// The state as the generated root serves it, shared with [FakePortwright] that reads it back.
struct Served(Arc<State>);

impl FakePortwrightLocal for Served {
    type Plug<'a> = &'a FakePlug;

    fn plug(&self) -> &FakePlug {
        &self.0.plug
    }

    type Console<'a> = &'a FakeConsole;

    fn console(&self, index: u32) -> Result<&FakeConsole, Error> {
        self.0.consoles.get(index as usize).ok_or_else(|| ErrorKind::BadIndex.into())
    }

    async fn console_valid_indices(&self, _cx: &CallContext) -> Result<ValidIndicesOwned, Error> {
        Ok(ValidIndicesOwned::List((0..CONSOLES as u32).map(UNib32).collect()))
    }

    type I2C<'a> = &'a FakeI2c;

    fn i2c(&self, index: u32) -> Result<&FakeI2c, Error> {
        let at = usize::try_from(index).map_err(|_| Error::from_kind(ErrorKind::BadIndex))?;
        self.0.i2cs.get(at).ok_or_else(|| Error::from_kind(ErrorKind::BadIndex))
    }

    async fn i2c_valid_indices(&self, _cx: &CallContext) -> Result<ValidIndicesOwned, Error> {
        Ok(ValidIndicesOwned::List((0..I2CS as u32).map(UNib32).collect()))
    }

    type Uart<'a> = &'a FakeUart;

    fn uart(&self, index: u32) -> Result<&FakeUart, Error> {
        let at = usize::try_from(index).map_err(|_| Error::from_kind(ErrorKind::BadIndex))?;
        self.0.uarts.get(at).ok_or_else(|| Error::from_kind(ErrorKind::BadIndex))
    }

    async fn uart_valid_indices(&self, _cx: &CallContext) -> Result<ValidIndicesOwned, Error> {
        Ok(ValidIndicesOwned::List((0..UARTS as u32).map(UNib32).collect()))
    }

    type Bank<'a> = &'a BankCell;

    fn bank(&self, index: u32) -> Result<&BankCell, Error> {
        let at = usize::try_from(index).map_err(|_| Error::from_kind(ErrorKind::BadIndex))?;
        self.0.banks.get(at).ok_or_else(|| Error::from_kind(ErrorKind::BadIndex))
    }

    async fn bank_valid_indices(&self, _cx: &CallContext) -> Result<ValidIndicesOwned, Error> {
        Ok(ValidIndicesOwned::Range(UNib32(0)..UNib32(BANKS)))
    }

    async fn ticks(&self, _cx: &CallContext) -> Result<ItemStream<u32>, Error> {
        Ok(item_stream(stream::iter((1..=TICKS).map(Ok))))
    }

    async fn set_mode(&self, _cx: &CallContext, mode: Mode, limit: Option<u16>) -> Result<Mode, CallError<FakeError>> {
        if limit == Some(0) {
            return Err(CallError::Api(FakeError::ZeroLimit));
        }
        hold(&self.0.mode, mode);
        Ok(mode)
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

    /// The mode `set_mode` set last; [Mode::Off] at first.
    pub fn mode(&self) -> Mode {
        held(&self.state.mode)
    }

    /// Whether bank `index` is enabled; `None` past the last bank.
    // spirit-level: allow(exact-units-plain-number) the index of the bank[] array, a plain u32 on the wire
    pub fn bank_enabled(&self, index: u32) -> Option<bool> {
        self.bank(index).map(|bank| held(&bank.enabled))
    }

    /// The threshold of bank `index`; `None` past the last bank.
    // spirit-level: allow(exact-units-plain-number) the index of the bank[] array, a plain u32 on the wire
    pub fn bank_threshold(&self, index: u32) -> Option<u16> {
        self.bank(index).map(|bank| held(&bank.threshold))
    }

    // spirit-level: allow(exact-units-plain-number) the index of the bank[] array, a plain u32 on the wire
    fn bank(&self, index: u32) -> Option<&BankCell> {
        self.state.banks.get(usize::try_from(index).ok()?)
    }

    /// The power cycles it ran, oldest first, at most [CYCLES_MAX].
    pub fn cycles(&self) -> Vec<Cycle> {
        self.state.plug.cycles.held().clone()
    }

    /// Its plug.
    pub fn plug(&self) -> &FakePlug {
        &self.state.plug
    }

    /// Its consoles, as `console[0]`, `console[1]`.
    pub fn consoles(&self) -> &[FakeConsole; CONSOLES] {
        &self.state.consoles
    }

    /// Its I2C buses, as `i2c[0]`, `i2c[1]`.
    pub fn i2cs(&self) -> &[FakeI2c; I2CS] {
        &self.state.i2cs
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
