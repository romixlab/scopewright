//! What `library` answers of the register maps the app has (DEC-2, I2C-3).
// TODO(DEC-2): serve the maps of sw_regmap.

use sw_library_api::{LibraryError, RegmapInfoOwned, RegmapPageOwned};
use wire_weaver::call::{CallError, Error};

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_regmap as _;

/// The register maps, by their ids.
pub(crate) fn list() -> Result<Vec<RegmapInfoOwned>, CallError<LibraryError>> {
    Err(Error::unimplemented("library.regmaps").into())
}

/// The registers of the map `id` from the register `from` on, or from the first.
pub(crate) fn page(_id: &str, _from: Option<&str>) -> Result<RegmapPageOwned, CallError<LibraryError>> {
    Err(Error::unimplemented("library.regmap").into())
}
