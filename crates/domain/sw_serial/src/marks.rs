//! What the serial ports leave in the app's own log (PLAT-15).

use logweaver_marks::Text;

/// Longest name of a port in a mark, in bytes: it shares a mark's 128 bytes of arguments with an error.
const NAME_HEAD_MAX: usize = 32;

fn head(name: &str) -> &str {
    &name[..name.floor_char_boundary(NAME_HEAD_MAX)]
}

/// The serial ports are not listed because of `error`.
pub(crate) fn not_listed(error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "serial.not_listed",
        "the serial ports could not be listed: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The port `name` is open.
pub(crate) fn opened(name: &str) {
    logweaver_marks::info!(name: "serial.opened", "serial port {port} is open", port: str = head(name));
}

/// The port `name` is closed.
pub(crate) fn closed(name: &str) {
    logweaver_marks::info!(name: "serial.closed", "serial port {port} is closed", port: str = head(name));
}

/// Reading the port `name` ended because of `error`.
pub(crate) fn lost(name: &str, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "serial.lost",
        "serial port {port} went away: {error}",
        port: str = head(name),
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}
