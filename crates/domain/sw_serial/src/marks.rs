//! What the serial ports leave in the app's own log (PLAT-15).

use logweaver_marks::Text;

/// Longest name of a port in a mark, in bytes: it shares a mark's 128 bytes of arguments with an error.
const NAME_HEAD_MAX: usize = 32;

/// Longest reason in a mark, in bytes: it is the mark's only argument.
const WHY_HEAD_MAX: usize = 120;

fn head(text: &str, len_max: usize) -> &str {
    &text[..text.floor_char_boundary(len_max)]
}

/// The serial ports are not listed; `why` is the reason the person is shown.
pub(crate) fn not_listed(why: &str) {
    logweaver_marks::warn!(name: "serial.not_listed", "the serial ports could not be listed: {why}", why: str = head(why, WHY_HEAD_MAX));
}

/// The port `name` is open.
pub(crate) fn opened(name: &str) {
    logweaver_marks::info!(name: "serial.opened", "serial port {port} is open", port: str = head(name, NAME_HEAD_MAX));
}

/// The port `name` is closed.
pub(crate) fn closed(name: &str) {
    logweaver_marks::info!(name: "serial.closed", "serial port {port} is closed", port: str = head(name, NAME_HEAD_MAX));
}

/// Reading the port `name` ended because of `error`.
pub(crate) fn lost(name: &str, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "serial.lost",
        "serial port {port} went away: {error}",
        port: str = head(name, NAME_HEAD_MAX),
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}
