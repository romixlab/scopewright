//! The view of a script (SCR-1): the text, its check, its runs and what they printed.
//!
//! [ScriptView] is what a script tile shows. It holds what it was told and asks through [ScriptAsk]; the tile turns
//! each ask into a command of the `scripts` area. The view starts nothing by itself.

mod ask;
mod editor;
mod output;
mod view;
mod widget;

pub use view::{ScriptAsk, ScriptView};

// TODO(SCR-1): the tile itself, a widget of sw_panels
use sw_panels as _;
use {egui as _, sw_api as _, sw_api_types as _, sw_script as _};
