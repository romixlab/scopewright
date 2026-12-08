//! What one feature asks of another (show this item, open this device, send these bytes), so features never depend
//! on each other.

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_items as _;
