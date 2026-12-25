//! The module programs of this PC for every contract (DATA-14). A shell until the programs of the exports move here.

// The edges of the crate map; each `as _` goes once code names the crate.
#[cfg(not(target_arch = "wasm32"))]
use eventfull_module_host as _;
#[cfg(not(target_arch = "wasm32"))]
use eventfull_table_client as _;
use sw_modules as _;
