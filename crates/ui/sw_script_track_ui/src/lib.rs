//! The scripts tied to places of the timeline (SCR-13), as the timeline shows them: a lane with a flag for each, the entries
//! of a lane's menu that put one, and the card that says what they do before their first play.
//!
//! [ScriptTrack] is a timeline's part in it. Each frame the timeline gives it its session, before and after it draws. It
//! starts no script itself: it tells the session how the timeline plays (`play`), and the session starts what play
//! meets. Every change is a command of `scripts.entries` or `view`, so an agent does the same.

mod armed;
mod bench;
mod calls;
mod caption;
mod card;
mod checks;
mod design;
mod flags;
mod known;
mod lane;
mod left;
mod look;
mod menu;
mod needs;
mod on_item;
mod open;
mod play;
mod shipped;
mod stage;
mod stretch;
mod track;
mod when;

pub use bench::{RUN_ON_BENCH, SHOW_RECORDING, STOP_BENCH};
pub use caption::{NEXT, hand};
pub use card::{PLAY_WITHOUT, RUN_THEM};
pub use checks::CHECK_MENU;
pub use design::{Pick, design, open_design, pick};
pub use lane::SCRIPTS_LANE;
pub use menu::{NEW_SCRIPT, PUT_MENU};
pub use on_item::{ON_ITEM, OnHeads, WAIT_FOR_IT};
pub use open::take_script;
pub use play::{Asker, is_leaving};
pub use stage::Stage;
pub use sw_script_api::{ScriptId, TextPlace};
pub use sw_script_ui::STAGE;
pub use track::ScriptTrack;
pub use when::{WHEN_MENU, WHILE_RECORDING};
