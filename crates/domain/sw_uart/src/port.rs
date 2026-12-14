//! A port as the calls of `ww_uart::Uart` that drive it: the paths of its methods in a device's API, the bytes of
//! their arguments, what their answers say. The arguments are laid out as wire_weaver lays out a method's: a struct
//! of them in order.

use core::fmt;
use ww_api::prelude::*;
use ww_self::{ApiBundleOwned, ApiLevelOwned};
use ww_si::Bytes;
use ww_uart::{CapabilitiesOwned, Second, UartConfig};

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
}

impl Method {
    /// Every item the terminal uses.
    pub const ALL: [Self; 5] = [Self::Capabilities, Self::Configure, Self::SendBreak, Self::TxPending, Self::Tx];

    /// Its name in the trait.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Capabilities => "capabilities",
            Self::Configure => "configure",
            Self::SendBreak => "send_break",
            Self::TxPending => "tx_pending",
            Self::Tx => "tx",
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
    let [capabilities, configure, send_break, tx_pending, tx] = Method::ALL.map(path);
    Some(Port {
        paths: [capabilities?, configure?, send_break?, tx_pending?, tx?],
    })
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

/// What the answer of `capabilities` says.
///
/// # Errors
///
/// [WireError] for bytes that are no such answer.
pub fn capabilities(bytes: &[u8]) -> Result<CapabilitiesOwned, WireError> {
    Ok(CapabilitiesOwned::from_ww_bytes_owned(bytes)?)
}

/// The line settings the answer of `configure` says were set.
///
/// # Errors
///
/// [WireError] for bytes that are no such answer.
pub fn configured(bytes: &[u8]) -> Result<UartConfig, WireError> {
    Ok(UartConfig::from_ww_bytes_owned(bytes)?)
}

/// The bytes the answer of `tx_pending` says wait to be sent.
///
/// # Errors
///
/// [WireError] for bytes that are no such answer.
pub fn pending(bytes: &[u8]) -> Result<Bytes<u32>, WireError> {
    Ok(Bytes::<u32>::from_ww_bytes_owned(bytes)?)
}
