//! Portwright's own functions: power switches and power cycle, the meter, plug, SBU and hub state, button and
//! switch events, USB Power Delivery offers.
//!
//! Each module holds what one panel shows, as a [Model](sw_tree::live::Model). [words] puts the dongle's typed
//! refusals into plain text, [send] makes the quantities it reads.

pub mod board;
pub mod driving;
pub mod info;
pub mod inputs;
pub mod meter;
pub mod pd;
pub mod pins;
pub mod power;
pub mod send;
pub mod settings;
pub mod words;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_describe as _;
use ww_board_info as _;
use ww_counters as _;
use ww_user_info as _;
