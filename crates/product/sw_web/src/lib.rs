//! The web build's entry (PLAT-6): starts the app in a browser page, on the device the page is about.
//!
//! `wasm-bindgen` makes one JavaScript module of this crate. Its default export loads the WebAssembly that lies beside
//! it and starts the app over the whole page, so a device's page needs one `import()` and one call. [device] says which
//! device the app opens on, [is_robot_demo] which demo, [place] which place of a recording and [project] which file of the page's own server. Everything else is for wasm32 alone.

mod address;
#[cfg(target_arch = "wasm32")]
mod files;
#[cfg(target_arch = "wasm32")]
mod page;
#[cfg(target_arch = "wasm32")]
mod pickers;
#[cfg(target_arch = "wasm32")]
mod renderer;
#[cfg(target_arch = "wasm32")]
mod tab;

pub use address::{ADDRESS_MAX, BadAddress, BadProject, PROJECT_ADDRESS_MAX, Parts, device, is_robot_demo, place, project};
