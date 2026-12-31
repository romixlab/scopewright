//! What a page's address names: the device it is about, a place in a recording and a project of the page's own server.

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

/// The bytes of a project's address in a page's own at most.
pub const PROJECT_ADDRESS_MAX: usize = 2048;

/// The end of a project file's name.
const PROJECT_END: &str = ".wwt";

/// Why `?project=` names no project that the page reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BadProject {
    /// Longer than [PROJECT_ADDRESS_MAX].
    TooLong,
    /// The browser cannot read it as an address, for this reason.
    NoAddress(String),
    /// It lies on another server than the page.
    OtherServer,
    /// It does not end with the name of a project file.
    NoProject,
}

impl fmt::Display for BadProject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLong => write!(f, "its address in ?project= is longer than {PROJECT_ADDRESS_MAX} bytes"),
            Self::NoAddress(why) => write!(f, "its address in ?project= is none: {why}"),
            Self::OtherServer => {
                f.write_str("it lies on another server, and a page reads projects only from its own: download the file and open it here")
            }
            Self::NoProject => write!(f, "its address in ?project= does not end with a project file ({PROJECT_END})"),
        }
    }
}

impl core::error::Error for BadProject {}

/// A whole address, as the browser takes it apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parts<'a> {
    /// Its scheme with the colon.
    pub protocol: &'a str,
    /// Its scheme, host and port.
    pub origin: &'a str,
    /// Its path, decoded.
    pub path: &'a str,
}

/// The file name of the project at `asked`, which a page from `origin` may read: it is on the page's own server.
///
/// # Errors
///
/// [BadProject], why the page does not read it.
pub fn project(asked: Parts<'_>, origin: &str) -> Result<String, BadProject> {
    // a blob: or filesystem: address has the page's origin too, and is no file of its server
    let is_web = matches!(asked.protocol, "http:" | "https:");
    if !is_web || asked.origin != origin {
        return Err(BadProject::OtherServer);
    }
    let name = asked.path.rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = name.strip_suffix(PROJECT_END).ok_or(BadProject::NoProject)?;
    if stem.is_empty() || name.chars().any(char::is_control) {
        return Err(BadProject::NoProject);
    }
    Ok(name.to_owned())
}

/// The link to a place in the part of a page's address after `#`, which a browser sends to no server (PLAT-86).
pub fn place(fragment: &str) -> Option<&str> {
    fragment.strip_prefix('#').filter(|text| sw_address::is_address(text))
}

/// Whether `?demo=` with `name` asks for the robot demo (PLAT-87); with no name, or one this build does not know, the page opens
/// the scenes.
pub fn is_robot_demo(name: &str) -> bool {
    name == "arm"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_demo_without_a_known_name_is_the_scenes() {
        assert!(is_robot_demo("arm"));
        for other in ["", "1", "Arm", "scenes"] {
            assert!(!is_robot_demo(other), "{other}");
        }
    }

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

    #[test]
    fn a_project_is_read_from_the_pages_own_server_alone() {
        let page = "https://scopewright.example";
        let at = |protocol, origin, path| project(Parts { protocol, origin, path }, page);
        assert_eq!(at("https:", page, "/shared/bench 1.wwt"), Ok("bench 1.wwt".to_owned()));
        for (protocol, origin) in [
            ("https:", "https://elsewhere.example"),
            ("https:", "https://scopewright.example:8443"),
            ("http:", "http://scopewright.example"),
            ("blob:", page),
            ("file:", "null"),
            ("data:", "null"),
        ] {
            assert_eq!(at(protocol, origin, "/bench.wwt"), Err(BadProject::OtherServer), "{protocol} {origin}");
        }
        for path in ["/", "/bench", "/.wwt", "/bench.wwt/", "/bench.wwt.html", "/a\nb.wwt"] {
            assert_eq!(at("https:", page, path), Err(BadProject::NoProject), "{path}");
        }
        assert_eq!(
            project(Parts { protocol: "file:", origin: "null", path: "/a.wwt" }, "null"),
            Err(BadProject::OtherServer)
        );
    }

    #[test]
    fn a_place_stands_after_the_hash() {
        let link = "scopewright:place?v=1&project=00000000000000000000000000000001";
        assert_eq!(place(&format!("#{link}")), Some(link));
        for other in ["", "#", "#chapter-2", link] {
            assert_eq!(place(other), None, "{other}");
        }
    }
}
