//! The view of a script (SCR-1): the text, its check, its runs and what they printed.
//!
//! `ScriptView` is what a script tile shows. It holds what it was told and asks through `ScriptAsk`; the tile turns
//! each ask into a command of the `scripts` area. The view starts nothing by itself.

mod ask;
mod card;
mod drafts;
mod editor;
mod layout;
mod left;
mod manage;
mod model;
mod output;
mod quit;
mod start;
mod tile;
mod view;
mod widget;
mod words;

pub use ask::commands_list;
pub use layout::{LAYOUT_TEXT, LayoutTextWidget};
pub use model::{create, create_as};
pub use quit::{QuitScripts, QuitStep, left_on_text};
pub use start::{STAGE, TRY, USE, design, try_out};
pub use sw_script::shipped::START_PAGE;
pub use widget::{SCRIPT, ScriptWidget};
