//! The line each UART port was last set to through the session, so the chunks recorded from its `rx` span their
//! bytes (UART-2).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_capture::Extent;
use sw_session_host::lock::locked;
use sw_uart::chunks::rx_extent;
use sw_uart::port::{Method, method_at};
use wire_weaver::by_path::PathAnswer;
use wire_weaver::call::Error;
use ww_self::ApiBundleOwned;
use ww_uart::UartConfig;

/// Most ports whose lines the session keeps; the chunks of a port past it are timed on the default line.
pub(crate) const LINES_MAX: usize = 256;

/// A port: the role of its device and its item path.
type PortKey = (String, Vec<u32>);

/// The line of each port the session set, by role and item path.
#[derive(Debug, Default)]
pub(crate) struct Lines(Mutex<BTreeMap<PortKey, UartConfig>>);

impl Lines {
    fn set(&self, port: PortKey, config: UartConfig) {
        let mut lines = locked(&self.0);
        if lines.len() < LINES_MAX || lines.contains_key(&port) {
            lines.insert(port, config);
        }
    }

    fn of(&self, port: &PortKey) -> Option<UartConfig> {
        locked(&self.0).get(port).cloned()
    }
}

/// The port whose `configure` is at `path` of `api`, if it is one.
pub(crate) fn configure_of(api: Option<&ApiBundleOwned>, path: &[u32]) -> Option<Vec<u32>> {
    match method_at(api?, path)? {
        (Method::Configure, port) => Some(port.to_vec()),
        _ => None,
    }
}

/// Keeps the line that a `configure` of the port `port` of the device under `role` answered with.
pub(crate) fn configured(lines: &Lines, role: &str, port: Vec<u32>, answer: &Result<PathAnswer, Error>) {
    let Ok(PathAnswer::Bytes(bytes)) = answer else { return };
    if let Ok(config) = sw_uart::port::answer::<UartConfig>(bytes) {
        lines.set((role.to_owned(), port), config);
    }
}

/// How long the items of the stream at `path` of the device under `role` last: a port's `rx` spans each chunk.
pub(crate) fn extent(lines: &Arc<Lines>, role: &str, api: &ApiBundleOwned, path: &[u32]) -> Option<Extent> {
    let (Method::Rx, port) = method_at(api, path)? else { return None };
    let (lines, port) = (Arc::clone(lines), (role.to_owned(), port.to_vec()));
    Some(rx_extent(Arc::new(move || lines.of(&port))))
}
