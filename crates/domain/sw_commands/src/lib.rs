//! Implements the command API: checks each call against the caller's policy, dispatches to the domain crates, logs
//! edits per actor.

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_actors as _;
use sw_api as _;
use sw_capture as _;
use sw_decode as _;
use sw_devices as _;
use sw_layouts as _;
use sw_session as _;
use sw_view_api as _;
