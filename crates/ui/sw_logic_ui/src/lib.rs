//! The logic analyzer panel: channels, rate, depth, trigger, and the state of the capture (LA-3).
//!
//! The [LogicPanel] shows one analyzer of a device and asks the session's commands, so what it does passes the gate as an
//! agent's would. Its settings are a [Draft], checked with `sw_logic::check` before anything is sent: what is refused shows
//! at its field. The [LogicWidget] puts it in a tab, opened from the device view as the dedicated view of
//! `ww_logic_analyzer::LogicAnalyzer`, and keeps the draft with the tab.

mod draft;
mod fields;
mod lines;
mod panel;
mod refusal;
mod request;
mod widget;
mod words;

pub use draft::{Draft, Line, When};
pub use panel::LogicPanel;
pub use widget::{LOGIC_ANALYZER, LogicWidget};
