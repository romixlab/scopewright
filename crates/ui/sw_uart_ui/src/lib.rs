//! The UART terminal: received text with escape codes, send, line settings.
//!
//! The [TerminalPanel] drives one port of a device through the session's commands as calls of `ww_uart::Uart`: it
//! sets the line, sends text or hex and sends a break, and draws what the port received as a terminal does. The
//! [UartWidget] puts it in a tab, opened from the device view as the dedicated view of a UART.

mod bars;
mod panel;
mod receiving;
mod request;
mod screen;
mod widget;

pub use panel::{SendSettings, TerminalPanel};
pub use widget::{UART_TERMINAL, UartWidget};
