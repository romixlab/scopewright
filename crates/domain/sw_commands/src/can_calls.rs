//! The commands of `session.can` that reach a real bus, as the gate reads them (CAN-7).

use serde_json::Value;
use sw_calls::Args;

/// The command that sends a frame once.
pub(crate) const SENDING: &str = "session.can.send";

/// The command that sends one again and again.
pub(crate) const SENDING_EVERY: &str = "session.can.send_every";

/// The command that ends a frame on a timer.
pub(crate) const STOPPING: &str = "session.can.stop_sending";

/// The role of the device on whose bus the call at `path` with `args` sends; `None` for any other call, and for arguments
/// that cannot be read, as such a call never runs.
pub(crate) fn sends_on(path: &str, args: &Args<'_>) -> Option<String> {
    if !matches!(path, SENDING | SENDING_EVERY) {
        return None;
    }
    let args: Value = serde_json::from_str(&args.full()?).ok()?;
    Some(args.get("bus")?.get("role")?.as_str()?.to_owned())
}
