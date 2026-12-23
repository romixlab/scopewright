//! What the terminal asks of the session: the port on the device of its role with what it can do, a change of its
//! line settings, a send and a break. Each goes through the session's commands, so it passes the gate as an agent's
//! would.

use futures_lite::{Stream, StreamExt as _, stream};
use sw_api::Caller;
use sw_tree::Path;
use sw_tree::device::{self, Reached};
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
    Up(Port, Box<CapabilitiesOwned>),
}

/// What a finished request gave; each the error's text when it failed.
pub(crate) enum Done {
    /// The port as now reached.
    Loaded(Result<Reach, String>),
    /// The line settings the port took.
    Configured(Result<UartConfig, String>),
    /// That many bytes were sent.
    Sent(Result<Bytes<u32>, String>),
    /// A break was sent.
    Broke(Result<(), String>),
    /// The keys typed on the screen or the terminal's answers were sent.
    Answered(Result<(), String>),
}

/// Reaches the port at `path` ("uart\[0\]") of the device of `role` and reads what it can do.
pub(crate) async fn load(api: Caller, role: String, path: String) -> Done {
    Done::Loaded(reach(api, role, &path).await)
}

async fn reach(api: Caller, role: String, path: &str) -> Result<Reach, String> {
    let model = match device::reach(api.clone(), role.clone()).await.map_err(|e| e.to_string())? {
        Reached::Absent => return Ok(Reach::Absent),
        Reached::Up { model: None, .. } => return Err("the device answers no introspection of its API".to_owned()),
        Reached::Up { model: Some(model), .. } => model,
    };
    let at = Path::parse(path, &model).map_err(|e| format!("{path}: {e}"))?.wire();
    let port = port::port(&model, &at).ok_or_else(|| format!("{path} is no UART"))?;
    let bytes = call(api, role, port.path(Method::Capabilities).to_vec(), Vec::new()).await?;
    let capabilities = port::answer::<CapabilitiesOwned>(&bytes).map_err(|e| e.to_string())?;
    Ok(Reach::Up(port, Box::new(capabilities)))
}

/// Calls the method at `path` of the device of `role` with the bytes `args`; the answer's bytes.
async fn call(api: Caller, role: String, path: Vec<u32>, args: Vec<u8>) -> Result<Vec<u8>, String> {
    let answer = device::request(api, role, path, PathOp::Call(args)).await.map_err(|e| e.to_string())?;
    answer.into_bytes().map_err(|e| e.to_string())
}

/// Sets the line settings of the port `port` of `role` to `config`.
pub(crate) async fn configure(api: Caller, role: String, port: Port, config: UartConfig) -> Done {
    let set = async {
        let args = port::configure_args(&config).map_err(|e| e.to_string())?;
        let bytes = call(api, role, port.path(Method::Configure).to_vec(), args).await?;
        port::answer::<UartConfig>(&bytes).map_err(|e| e.to_string())
    };
    Done::Configured(set.await)
}

/// Sends `bytes` on the port `port` of `role`, cut into the items of its `tx` sink.
async fn transmit(api: Caller, role: String, port: &Port, bytes: &[u8]) -> Result<(), String> {
    let items: Vec<Vec<u8>> = sw_uart::send::items(bytes).map(<[u8]>::to_vec).collect();
    let op = PathOp::Sink(item_source(stream::iter(items)));
    device::request(api, role, port.path(Method::Tx).to_vec(), op)
        .await
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Sends what the person typed, `bytes`, on the port `port` of `role`.
pub(crate) async fn send(api: Caller, role: String, port: Port, bytes: Vec<u8>) -> Done {
    let count = u32::try_from(bytes.len()).map(Bytes::new).map_err(|e| e.to_string());
    Done::Sent(transmit(api, role, &port, &bytes).await.and(count))
}

/// Sends `bytes`, keys typed on the screen or the terminal's answers, on the port `port` of `role`.
pub(crate) async fn answer(api: Caller, role: String, port: Port, bytes: Vec<u8>) -> Done {
    Done::Answered(transmit(api, role, &port, &bytes).await)
}

/// What the port's `rx` stream gives.
pub(crate) enum Rx {
    /// The stream opened.
    Opened,
    /// One of its items.
    Item(Result<Positioned<Vec<u8>>, Error>),
    /// It did not open, for this reason.
    Refused(String),
}

/// Opens the `rx` stream of the port `port` of `role`, then gives its items.
pub(crate) fn rx(api: Caller, role: String, port: &Port) -> impl Stream<Item = Rx> + Send + use<> {
    let path = port.path(Method::Rx).to_vec();
    let opened = async move {
        let answer = device::request(api, role, path, PathOp::Open(Vec::new())).await;
        answer
            .map_err(|e| e.to_string())
            .and_then(|answer| answer.into_positioned().map_err(|e| e.to_string()))
    };
    stream::once_future(opened).flat_map(|opened| match opened {
        Ok(items) => stream::once(Rx::Opened).chain(items.map(Rx::Item)).boxed(),
        Err(why) => stream::once(Rx::Refused(why)).boxed(),
    })
}

/// Sends a break of [break_length](crate::panel::break_length) on the port `port` of `role`.
pub(crate) async fn send_break(api: Caller, role: String, port: Port) -> Done {
    let sent = async {
        let args = port::break_args(crate::panel::break_length()).map_err(|e| e.to_string())?;
        call(api, role, port.path(Method::SendBreak).to_vec(), args).await.map(drop)
    };
    Done::Broke(sent.await)
}
