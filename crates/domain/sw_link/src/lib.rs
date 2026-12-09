//! Connections between Scopewright processes over wire_weaver byte streams: decoder workers here or on another
//! machine, later a session served elsewhere.

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_decode_api as _;
