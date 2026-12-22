//! What `library` answers of the decoders the app links (DEC-1).
// TODO(DEC-1): serve the decoders of sw_decode.

use sw_library_api::{DecoderDetailOwned, DecoderInfoOwned, LibraryError};
use wire_weaver::call::{CallError, Error};

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_decode as _;

/// The decoders, by their ids.
pub(crate) fn list() -> Result<Vec<DecoderInfoOwned>, CallError<LibraryError>> {
    Err(Error::unimplemented("library.decoders").into())
}

/// The decoder `id` with its inputs, outputs and parameters.
pub(crate) fn detail(_id: &str) -> Result<DecoderDetailOwned, CallError<LibraryError>> {
    Err(Error::unimplemented("library.decoder").into())
}
