//! The agent tile (AI-25): an agent's program in a terminal, its start and end, and the approvals it waits for.
//!
//! [AgentWidget] is the tile. `sw_agent` knows the programs that run, by tile, so a tile rebuilt on another page or in
//! another window shows the program it left. The area the agent talks in is behind one trait, `area::Area`: a terminal
//! today, and another view of an agent can take its place without a change to the rest of the tile.
//!
//! [StartPanel] is the app's left panel that starts an agent in a tile (AI-38), on the same settings as the tile's page.
//!
//! A browser starts no program: the web build has the tile and the panel with their presets off.

mod area;
mod ask;
mod asked;
mod ended;
mod foot;
mod linked;
mod links;
mod question;
#[cfg(not(target_arch = "wasm32"))]
mod running;
mod sign;
#[cfg(not(target_arch = "wasm32"))]
mod skill;
mod start;
mod strip;
mod title;
mod widget;

pub use question::{EndAnswer, EndQuestion};
#[cfg(not(target_arch = "wasm32"))]
pub use skill::SkillPanel;
pub use start::{StartAsk, StartPanel};
pub use widget::{AGENT, AGENT_INFO, AGENT_WIDGET, AgentWidget, is_agent, kept_of, tile_of};
