//! What the terminal asks of the session: the port on the device of its role with what it can do, a change of its
//! line settings, a send and a break. Each goes through the session's commands, so it passes the gate as an agent's
//! would.

use futures_lite::{Stream, StreamExt as _, stream};
use sw_api::Caller;
use sw_tree::Path;
use sw_tree::device::{self, DeviceError, Reached, Target};
use sw_uart::port::{self, Method, Port};
use wire_weaver::by_path::PathOp;
use wire_weaver::call::{Error, item_source};
use wire_weaver::stream::Positioned;
use ww_si::Bytes;
use ww_uart::{CapabilitiesOwned, UartConfig};

/// Where the port stands.
#[derive(Debug, Clone)]
pub(crate) enum Reach {
    /// No device is connected under the role.
    Absent,
    /// The device is connected and has the port, which can do this.
    Up(At, Box<CapabilitiesOwned>),
}

/// The port of a connected device, and the API its paths are of: a request reaches that one or none.
#[derive(Debug, Clone)]
pub(crate) struct At {
    to: Target,
    port: Port,
}

/// Why the device did not do a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    /// In words.
    pub(crate) why: String,
    /// The device has another API than the one the port was found in: it is reached anew.
    pub(crate) is_changed: bool,
}

impl Refusal {
    fn plain(why: impl ToString) -> Self {
        Self { why: why.to_string(), is_changed: false }
    }
}

impl From<DeviceError> for Refusal {
    fn from(error: DeviceError) -> Self {
        Self { why: error.to_string(), is_changed: error.is_changed() }
    }
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.why)
    }
}

/// What a finished request gave; each the error's text when it failed.
pub(crate) enum Done {
    /// The port as now reached.
    Loaded(Result<Reach, String>),
    /// The line settings the port took.
    Configured(Result<UartConfig, Refusal>),
    /// That many bytes were sent.
    Sent(Result<Bytes<u32>, Refusal>),
    /// A break was sent.
    Broke(Result<(), Refusal>),
    /// The keys typed on the screen or the terminal's answers were sent.
    Answered(Result<(), Refusal>),
}

impl Done {
    /// Whether the device did not do it since it has another API than the one the port was found in.
    pub(crate) fn is_changed(&self) -> bool {
        let refusal = match self {
            Self::Loaded(_) => None,
            Self::Configured(set) => set.as_ref().err(),
            Self::Sent(sent) => sent.as_ref().err(),
            Self::Broke(sent) | Self::Answered(sent) => sent.as_ref().err(),
        };
        refusal.is_some_and(|refusal| refusal.is_changed)
    }
}

/// Reaches the port at `path` ("uart\[0\]") of the device of `role` and reads what it can do.
pub(crate) async fn load(api: Caller, role: String, path: String) -> Done {
    Done::Loaded(reach(api, role, &path).await)
}

async fn reach(api: Caller, role: String, path: &str) -> Result<Reach, String> {
    let tagged = match device::reach(api.clone(), role.clone()).await.map_err(|e| e.to_string())? {
        Reached::Absent => return Ok(Reach::Absent),
        Reached::Up { model: None, .. } => return Err("the device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(tagged), .. } => tagged,
    };
    let at = Path::parse(path, &tagged.model).map_err(|e| format!("{path}: {e}"))?.wire();
    let port = port::port(&tagged.model, &at).ok_or_else(|| format!("{path} is no UART"))?;
    let at = At { to: Target::new(role, &tagged), port };
    let bytes = call(api, &at, Method::Capabilities, Vec::new()).await.map_err(|refusal| refusal.why)?;
    let capabilities = port::answer::<CapabilitiesOwned>(&bytes).map_err(|e| e.to_string())?;
    Ok(Reach::Up(at, Box::new(capabilities)))
}

/// Calls `method` of the port `at` with the bytes `args`; the answer's bytes.
async fn call(api: Caller, at: &At, method: Method, args: Vec<u8>) -> Result<Vec<u8>, Refusal> {
    let answer = device::request(api, at.to.clone(), at.port.path(method).to_vec(), PathOp::Call(args)).await?;
    answer.into_bytes().map_err(Refusal::plain)
}

/// Sets the line settings of the port `at` to `config`.
pub(crate) async fn configure(api: Caller, at: At, config: UartConfig) -> Done {
    let set = async {
        let args = port::configure_args(&config).map_err(Refusal::plain)?;
        let bytes = call(api, &at, Method::Configure, args).await?;
        port::answer::<UartConfig>(&bytes).map_err(Refusal::plain)
    };
    Done::Configured(set.await)
}

/// Sends `bytes` on the port `at`, cut into the items of its `tx` sink.
async fn transmit(api: Caller, at: At, bytes: &[u8]) -> Result<(), Refusal> {
    let items: Vec<Vec<u8>> = sw_uart::send::items(bytes).map(<[u8]>::to_vec).collect();
    let op = PathOp::Sink(item_source(stream::iter(items)));
    let path = at.port.path(Method::Tx).to_vec();
    device::request(api, at.to, path, op).await.map(drop).map_err(Refusal::from)
}

/// Sends what the person typed, `bytes`, on the port `at`.
pub(crate) async fn send(api: Caller, at: At, bytes: Vec<u8>) -> Done {
    let count = u32::try_from(bytes.len()).map(Bytes::new).map_err(Refusal::plain);
    Done::Sent(transmit(api, at, &bytes).await.and(count))
}

/// Sends `bytes`, keys typed on the screen or the terminal's answers, on the port `at`.
pub(crate) async fn answer(api: Caller, at: At, bytes: Vec<u8>) -> Done {
    Done::Answered(transmit(api, at, &bytes).await)
}

/// What the port's `rx` stream gives.
pub(crate) enum Rx {
    /// The stream opened.
    Opened,
    /// One of its items.
    Item(Result<Positioned<Vec<u8>>, Error>),
    /// It did not open, for this reason.
    Refused(Refusal),
}

/// Opens the `rx` stream of the port `at`, then gives its items.
pub(crate) fn rx(api: Caller, at: At) -> impl Stream<Item = Rx> + Send + use<> {
    let path = at.port.path(Method::Rx).to_vec();
    let opened = async move {
        let answer = device::request(api, at.to, path, PathOp::Open(Vec::new())).await?;
        answer.into_positioned().map_err(Refusal::plain)
    };
    stream::once_future(opened).flat_map(|opened| match opened {
        Ok(items) => stream::once(Rx::Opened).chain(items.map(Rx::Item)).boxed(),
        Err(why) => stream::once(Rx::Refused(why)).boxed(),
    })
}

/// Sends a break of [break_length](crate::panel::break_length) on the port `at`.
pub(crate) async fn send_break(api: Caller, at: At) -> Done {
    let sent = async {
        let args = port::break_args(crate::panel::break_length()).map_err(Refusal::plain)?;
        call(api, &at, Method::SendBreak, args).await.map(drop)
    };
    Done::Broke(sent.await)
}
