//! The UART terminal: received text with escape codes, send, line settings.
//!
//! The [TerminalPanel] drives one port of a device through the session's commands as calls of `ww_uart::Uart`: it
//! sets the line, sends text or hex and sends a break, and draws what the port received as a terminal does. The
//! [UartWidget] puts it in a tab, opened from the device view as the dedicated view of a UART.
//!
//! The [TerminalWidget] is the terminal a person opens in one step (UART-5): a list of everything a terminal can open,
//! then the port chosen under a head of one row, with the settings this PC keeps of it (UART-6). [PortList] is that
//! list for the command palette too.

mod bars;
mod connecting;
mod head;
mod keeper;
mod live;
mod panel;
mod pick;
mod ports;
mod receiving;
mod recording;
mod request;
mod screen;
mod tile;
mod widget;

pub use panel::{SendSettings, TerminalPanel};
pub use ports::{PortDevice, PortList, PortRow, Ports};
pub use tile::TerminalWidget;
pub use widget::{UART_TERMINAL, UartWidget};
