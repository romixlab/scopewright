//! The view of a script (SCR-1): the text, its check, its runs and what they printed.
//!
//! [ScriptView] is what a script tile shows. It holds what it was told and asks through [ScriptAsk]; the tile turns
//! each ask into a command of the `scripts` area. The view starts nothing by itself.

mod ask;
mod editor;
mod model;
mod output;
mod tile;
mod view;
mod widget;
mod words;

pub use view::{Back, Changed, Fault, ScriptAsk, ScriptView};
pub use widget::{SCRIPT, SCRIPT_INFO, ScriptWidget};
