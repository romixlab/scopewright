//! Texas Instruments BQ769x2 battery monitors: direct commands and subcommands decoded from I2C transactions.

#![no_std]

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_decode_api as _;
use sw_items as _;
use sw_regmap as _;
