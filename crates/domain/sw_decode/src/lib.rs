//! The decoder host: the registry of decoders, attaching one to tracks, running it in the app, in a worker process
//! or on another machine.

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_capture as _;
use sw_decode_api as _;
use sw_items as _;
use sw_link as _;
