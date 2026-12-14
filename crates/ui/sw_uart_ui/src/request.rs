//! What the terminal asks of the session: the port on the device of its role with what it can do, a change of its
//! line settings, a send and a break. Each goes through the session's commands, so it passes the gate as an agent's
//! would.

use futures_lite::stream;
use sw_tree::device::{self, Reached};
use sw_tree::{Api, Path};
use sw_uart::port::{self, Method, Port};
use wire_weaver::by_path::PathOp;
use wire_weaver::call::item_source;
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
}

/// Reaches the port at `path` ("uart\[0\]") of the device of `role` and reads what it can do.
pub(crate) async fn load(api: Api, role: String, path: String) -> Done {
    Done::Loaded(reach(api, role, &path).await)
}

async fn reach(api: Api, role: String, path: &str) -> Result<Reach, String> {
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
async fn call(api: Api, role: String, path: Vec<u32>, args: Vec<u8>) -> Result<Vec<u8>, String> {
    let answer = device::request(api, role, path, PathOp::Call(args)).await.map_err(|e| e.to_string())?;
    answer.into_bytes().map_err(|e| e.to_string())
}

/// Sets the line settings of the port `port` of `role` to `config`.
pub(crate) async fn configure(api: Api, role: String, port: Port, config: UartConfig) -> Done {
    let set = async {
        let args = port::configure_args(&config).map_err(|e| e.to_string())?;
        let bytes = call(api, role, port.path(Method::Configure).to_vec(), args).await?;
        port::answer::<UartConfig>(&bytes).map_err(|e| e.to_string())
    };
    Done::Configured(set.await)
}

/// Sends `bytes` on the port `port` of `role`, cut into the items of its `tx` sink.
pub(crate) async fn send(api: Api, role: String, port: Port, bytes: Vec<u8>) -> Done {
    let count = u32::try_from(bytes.len()).map(Bytes::new).map_err(|e| e.to_string());
    let items: Vec<Vec<u8>> = sw_uart::send::items(&bytes).map(<[u8]>::to_vec).collect();
    let op = PathOp::Sink(item_source(stream::iter(items)));
    let sent = device::request(api, role, port.path(Method::Tx).to_vec(), op).await.map_err(|e| e.to_string());
    Done::Sent(sent.and(count))
}

/// Sends a break of [break_length](crate::panel::break_length) on the port `port` of `role`.
pub(crate) async fn send_break(api: Api, role: String, port: Port) -> Done {
    let sent = async {
        let args = port::break_args(crate::panel::break_length()).map_err(|e| e.to_string())?;
        call(api, role, port.path(Method::SendBreak).to_vec(), args).await.map(drop)
    };
    Done::Broke(sent.await)
}
