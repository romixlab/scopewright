//! The view of a script (SCR-1): the text, its check, its runs and what they printed.
//!
//! [ScriptView] is what a script tile shows. It holds what it was told and asks through [ScriptAsk]; the tile turns
//! each ask into a command of the `scripts` area. The view starts nothing by itself.

mod ask;
mod drafts;
mod editor;
mod left;
mod manage;
mod model;
mod output;
mod quit;
mod tile;
mod view;
mod widget;
mod words;

pub use quit::{QuitScripts, QuitStep, STILL_ON_CLOSE, STILL_ON_STAY, STILL_ON_TITLE};
pub use widget::{SCRIPT, ScriptWidget};
