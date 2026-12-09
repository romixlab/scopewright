//! The command API root: every action a person, an agent or a script can take, one wire_weaver trait per area, each
//! with its effect.

#![no_std]

/// The contract's version: raised with every change of its schema snapshot (`schema/v{VERSION}.json`).
pub const VERSION: u32 = 1;

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_actors_api as _;
use sw_capture_api as _;
use sw_devices_api as _;
use sw_layouts_api as _;
use sw_library_api as _;
use sw_session_api as _;
use sw_view_api as _;
