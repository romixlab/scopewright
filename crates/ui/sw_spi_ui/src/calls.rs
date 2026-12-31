//! What the panel asks of the session: the bus on the device of its role, a transfer, and a change of how the bus runs.

use sw_api::Caller;
use sw_api::sw_session_api::JobId;
use sw_tree::Path;
use sw_tree::device::{self, Reached, Target};
use wire_weaver::by_path::{PathOp, decode, encode};
use ww_api::prelude::{DeserializeShrinkWrapOwned, MaxLen};
use ww_spi::{SPI_MAX, SpiCapabilitiesOwned, SpiConfig, SpiError};

/// The bytes of one transfer, as the bus takes and answers them.
pub(crate) type Data = MaxLen<Vec<u8>, { SPI_MAX.get() as usize }>;

/// Where the bus stands.
#[derive(Debug, Clone)]
pub(crate) enum Reach {
    /// No device is connected under the role.
    Absent,
    /// The device is connected and has the bus.
    Up(Bus),
}

/// The bus of a connected device.
#[derive(Debug, Clone)]
pub(crate) struct Bus {
    /// Its device, and the API the paths were read from.
    pub(crate) target: Target,
    /// The path of its full duplex transfer.
    pub(crate) transfer: Vec<u32>,
    /// The path of what changes its configuration.
    pub(crate) configure: Vec<u32>,
    /// Whether it has a monitor: a device without the hardware leaves it out.
    pub(crate) has_monitor: bool,
    /// What it supports, or why the device does not tell.
    pub(crate) limits: Result<SpiCapabilitiesOwned, String>,
}

/// What came back of a transfer.
#[derive(Debug, Clone)]
pub(crate) struct Answer {
    /// The bytes sent.
    pub(crate) out: Vec<u8>,
    /// The bytes that came back, or why the bus did not do it.
    pub(crate) back: Result<Vec<u8>, String>,
}

/// What a finished request gave; each the error's text when it failed.
pub(crate) enum Done {
    /// The bus as now reached.
    Loaded(Result<Reach, String>),
    /// The transfer was made.
    Sent(Answer),
    /// The bus runs as this says now.
    SetUp(Result<SpiConfig, String>),
    /// The bus is watched by this job.
    Watched(Result<JobId, String>),
    /// The watch was told to stop.
    Stopped(Result<(), String>),
}

/// Reaches the bus at `path` ("spi\[0\]") of the device of `role`. Nothing on the device changes.
pub(crate) async fn load(api: Caller, role: String, path: String) -> Done {
    Done::Loaded(reach(api, role, &path).await)
}

async fn reach(api: Caller, role: String, path: &str) -> Result<Reach, String> {
    let tagged = match device::reach(api.clone(), role.clone()).await.map_err(|error| error.to_string())? {
        Reached::Absent => return Ok(Reach::Absent),
        Reached::Up { model: None, .. } => return Err("the device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(tagged), .. } => tagged,
    };
    let target = Target::new(role, &tagged);
    let item = |name: &str| {
        let named = format!("{path}.{name}");
        Path::parse(&named, &tagged.model)
            .map(|path| path.wire())
            .map_err(|error| format!("{named}: {error}"))
    };
    let (transfer, configure, capabilities) = (item("transfer")?, item("configure")?, item("capabilities")?);
    let has_monitor = item("monitor").is_ok();
    Ok(Reach::Up(Bus {
        transfer,
        configure,
        has_monitor,
        limits: call(api, target.clone(), capabilities, Vec::new()).await,
        target,
    }))
}

/// Sends `out` on `bus` in one transfer.
pub(crate) async fn transfer(api: Caller, bus: Bus, out: Vec<u8>) -> Done {
    let back = clocked(api, bus, out.clone()).await;
    Done::Sent(Answer { out, back })
}

async fn clocked(api: Caller, bus: Bus, out: Vec<u8>) -> Result<Vec<u8>, String> {
    let out: Data = MaxLen::new(out).map_err(|error| error.to_string())?;
    let args = encode(&out).map_err(|error| error.to_string())?;
    let back: Result<Data, SpiError> = call(api, bus.target, bus.transfer, args).await?;
    back.map(MaxLen::into_inner).map_err(|error| error.to_string())
}

/// Sets `bus` up as `config` says; the bus answers what it really set.
pub(crate) async fn configure(api: Caller, bus: Bus, config: SpiConfig) -> Done {
    Done::SetUp(set_up(api, bus, config).await)
}

async fn set_up(api: Caller, bus: Bus, config: SpiConfig) -> Result<SpiConfig, String> {
    let args = encode(&config).map_err(|error| error.to_string())?;
    let set: Result<SpiConfig, SpiError> = call(api, bus.target, bus.configure, args).await?;
    set.map_err(|error| error.to_string())
}

/// The answer of the method at `path` of `target`, called with the encoded `args`.
async fn call<T: DeserializeShrinkWrapOwned>(api: Caller, target: Target, path: Vec<u32>, args: Vec<u8>) -> Result<T, String> {
    let answer = device::request(api, target, path, PathOp::Call(args)).await.map_err(|error| error.to_string())?;
    let bytes = answer.into_bytes().map_err(|error| error.to_string())?;
    decode(&bytes).map_err(|error| error.to_string())
}
