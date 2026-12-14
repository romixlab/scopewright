//! A port as the calls of `ww_uart::Uart` that drive it: the paths of its methods in a device's API, the bytes of
//! their arguments, what their answers say. The arguments are laid out as wire_weaver lays out a method's: a struct
//! of them in order.

use core::fmt;
use ww_api::prelude::*;
use ww_self::{ApiBundleOwned, ApiLevelOwned};
use ww_uart::{Second, UartConfig};

/// The crate of the trait a port serves.
pub const UART_CRATE: &str = "ww_uart";
/// The trait a port serves.
pub const UART_TRAIT: &str = "Uart";

/// An item of `ww_uart::Uart` the terminal uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// `capabilities`: what the port can do.
    Capabilities,
    /// `configure`: sets the line settings, answers those set.
    Configure,
    /// `send_break`: holds TX low for a time.
    SendBreak,
    /// `tx_pending`: bytes queued and not sent yet.
    TxPending,
    /// `tx`: the sink of the bytes to send.
    Tx,
    /// `rx`: the counted stream of the chunks received.
    Rx,
}

impl Method {
    /// Every item the terminal uses.
    pub const ALL: [Self; 6] = [
        Self::Capabilities,
        Self::Configure,
        Self::SendBreak,
        Self::TxPending,
        Self::Tx,
        Self::Rx,
    ];

    /// Its name in the trait.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Capabilities => "capabilities",
            Self::Configure => "configure",
            Self::SendBreak => "send_break",
            Self::TxPending => "tx_pending",
            Self::Tx => "tx",
            Self::Rx => "rx",
        }
    }
}

/// The item paths of a port's items, as a device's API has them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    paths: [Vec<u32>; Method::ALL.len()],
}

impl Port {
    /// The item path of `method`.
    #[must_use]
    pub fn path(&self, method: Method) -> &[u32] {
        let at = Method::ALL.iter().position(|each| *each == method).expect("ALL lists every method");
        &self.paths[at]
    }
}

/// Whether `level` is `ww_uart::Uart`.
fn is_uart(level: &ApiLevelOwned, model: &ApiBundleOwned) -> bool {
    level.trait_name == UART_TRAIT && model.crate_name(level.crate_idx.0).is_ok_and(|krate| krate == UART_CRATE)
}

/// The port at the item path `port` of `model`; `None` when it is no `ww_uart::Uart`.
#[must_use]
pub fn port(model: &ApiBundleOwned, port: &[u32]) -> Option<Port> {
    let chain = model.item_chain(port)?;
    let (trait_item, _) = chain.last()?;
    let level = trait_item.get_as_level(model).ok()?;
    if !is_uart(level, model) {
        return None;
    }
    let path = |method: Method| {
        let item = level.items.iter().find(|item| item.ident == method.name())?;
        Some(port.iter().copied().chain([item.id.0]).collect())
    };
    let paths: Option<Vec<Vec<u32>>> = Method::ALL.into_iter().map(path).collect();
    let paths = paths?.try_into().ok()?;
    Some(Port { paths })
}

/// The port whose `method` is at the item path `path` of `model`, and the port's item path; `None` for a path of any
/// other item.
#[must_use]
pub fn method_at<'p>(model: &ApiBundleOwned, path: &'p [u32]) -> Option<(Method, &'p [u32])> {
    let (_, at) = path.split_last()?;
    let found = port(model, at)?;
    let method = Method::ALL.into_iter().find(|method| found.path(*method) == path)?;
    Some((method, at))
}

/// The arguments of `configure`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
struct ConfigureArgsOwned {
    config: UartConfig,
}

/// The arguments of `send_break`.
#[derive_shrink_wrap(owned)]
#[derive(Debug, Clone, PartialEq)]
struct BreakArgsOwned {
    duration: Second,
}

/// Why bytes are no call or no answer of a method of the port.
#[derive(Debug)]
pub struct WireError(ShrinkWrapError);

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the UART call's bytes are garbled: {}", self.0)
    }
}

impl core::error::Error for WireError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        Some(&self.0)
    }
}

impl From<ShrinkWrapError> for WireError {
    fn from(error: ShrinkWrapError) -> Self {
        Self(error)
    }
}

/// The argument bytes of `configure` with `config`.
///
/// # Errors
///
/// [WireError] when they don't serialize, which they always do.
pub fn configure_args(config: &UartConfig) -> Result<Vec<u8>, WireError> {
    Ok(ConfigureArgsOwned { config: config.clone() }.to_ww_bytes_owned()?)
}

/// The argument bytes of `send_break` for `duration`.
///
/// # Errors
///
/// [WireError] when they don't serialize, which they always do.
pub fn break_args(duration: Second) -> Result<Vec<u8>, WireError> {
    Ok(BreakArgsOwned { duration }.to_ww_bytes_owned()?)
}

/// What the answer of a method says: `CapabilitiesOwned` of `capabilities`, the `UartConfig` set of `configure`,
/// the `Bytes<u32>` waiting of `tx_pending`; also an `RxChunkOwned` of `rx`.
///
/// # Errors
///
/// [WireError] for bytes that are no such answer.
pub fn answer<T: DeserializeShrinkWrapOwned>(bytes: &[u8]) -> Result<T, WireError> {
    Ok(T::from_ww_bytes_owned(bytes)?)
}
