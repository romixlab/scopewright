//! Which device a page is about.

use core::fmt;

/// The bytes of a device's address in a page's own at most.
pub const ADDRESS_MAX: usize = 256;

/// Where a device serves WireWeaver over WebSocket.
const PATH: &str = "/ww";

/// Why `?device=` names no device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BadAddress {
    /// Longer than [ADDRESS_MAX].
    TooLong,
    /// No WebSocket address: what was given.
    NotWebSocket(String),
}

impl fmt::Display for BadAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "the device's address in ?device= is longer than {ADDRESS_MAX} bytes"),
            Self::NotWebSocket(given) => {
                write!(
                    f,
                    "?device={given} is no device's address: it starts with ws:// or wss://, such as ws://10.0.0.1/ww"
                )
            }
        }
    }
}

impl core::error::Error for BadAddress {}

/// The WebSocket address of the device a page is about: the one `asked` for with `?device=`, else the one that served
/// the page from `host`. `None` on the app's own `site`, which belongs to no device.
///
/// # Errors
///
/// [BadAddress] for an `asked` that is no WebSocket address.
pub fn device(asked: Option<&str>, host: &str, site: bool) -> Result<Option<String>, BadAddress> {
    match asked {
        Some(asked) if asked.len() > ADDRESS_MAX => Err(BadAddress::TooLong),
        Some(asked) if names_host(asked) => Ok(Some(asked.to_owned())),
        Some(asked) => Err(BadAddress::NotWebSocket(asked.to_owned())),
        None if site || host.is_empty() => Ok(None),
        None => Ok(Some(format!("ws://{host}{PATH}"))),
    }
}

/// Whether `url` is a WebSocket address with a host.
fn names_host(url: &str) -> bool {
    let rest = url.strip_prefix("ws://").or_else(|| url.strip_prefix("wss://"));
    rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_devices_page_is_about_that_device() {
        assert_eq!(device(None, "10.156.97.1", false), Ok(Some("ws://10.156.97.1/ww".to_owned())));
    }

    #[test]
    fn the_site_is_about_the_device_it_is_asked_for_alone() {
        assert_eq!(device(None, "scopewright.vhrd.tech", true), Ok(None));
        let asked = "ws://10.156.97.1/ww";
        assert_eq!(device(Some(asked), "scopewright.vhrd.tech", true), Ok(Some(asked.to_owned())));
        assert_eq!(device(None, "", false), Ok(None), "a page from a file has no host");
    }

    #[test]
    fn an_address_that_is_no_websocket_is_refused() {
        for bad in ["", "http://10.0.0.1/ww", "ws://", "ws:///ww", "javascript:alert(1)"] {
            assert_eq!(device(Some(bad), "h", true), Err(BadAddress::NotWebSocket(bad.to_owned())), "{bad}");
        }
        assert_eq!(device(Some(&format!("ws://{}", "a".repeat(ADDRESS_MAX))), "h", true), Err(BadAddress::TooLong));
    }
}
