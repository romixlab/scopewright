//! The decoder worker: a process that runs decoders outside the app, so a bad packet ends one worker and not the
//! session.

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_decode_api as _;
use sw_decode_bq769x2 as _;
use sw_decode_dbc as _;
use sw_decode_usb_pd as _;
use sw_items as _;
