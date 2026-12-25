//! Select anything (PLAT-79): the drawing tools of a window, the menu beside a drawing, the comment on an area (TL-364).
//!
//! The parts are drawn here and decide nothing: the app hands in what can be done ([menu::Offer]) and follows the
//! [menu::Choice] the person made. [menu::entries] is the one list of what a drawing offers, for the menu beside it and
//! for the right-click menu of a timeline's selection alike.

pub mod comment;
pub mod menu;
pub mod tools;

// what the menu's and the comment's drawing take (PLAT-79, TL-364)
use egui as _;
use sw_api as _;
use sw_commands as _;
use sw_panels as _;
use ve_theme as _;
