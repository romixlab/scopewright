//! The folder of the web build (PLAT-6): [pack()] makes it from the workspace, [Server] serves it to browsers.
//!
//! The folder holds the app once, under its version, and one small module per device API whose start page loads the
//! app: [API_PATHS] lists them. The same sources, toolchain and lock file make the same bytes, and [Manifest] names
//! every file with its size and SHA-256, so whoever publishes the folder can check what arrived.

mod error;
mod pack;
mod serve;
mod site;

pub use error::Error;
pub use pack::libraries;
pub use pack::pack;
pub use serve::{Server, WORKERS};
pub use site::{
    API_PATHS, BROTLI_MAX, FileEntry, LIBRARIES, MANIFEST, Manifest, Packed, START_PAGE, app_folder, gzip, sha256, write, write_entry,
};
