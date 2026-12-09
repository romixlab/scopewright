//! `library`, every command refused as not served yet.

use super::Unserved;
use wire_weaver::CallContext;
use wire_weaver::call::Error;

impl sw_library_api::Library for Unserved {
    async fn decoders(
        &self,
        _cx: &CallContext,
    ) -> Result<
        wire_weaver::shrink_wrap::MaxLen<Vec<sw_library_api::DecoderInfoOwned>, 256>,
        wire_weaver::call::CallError<sw_library_api::LibraryError>,
    > {
        Err(Error::unimplemented("library.decoders").into())
    }

    async fn decoder(
        &self,
        _cx: &CallContext,
        _id: wire_weaver::shrink_wrap::MaxLen<String, 64>,
    ) -> Result<sw_library_api::DecoderDetailOwned, wire_weaver::call::CallError<sw_library_api::LibraryError>> {
        Err(Error::unimplemented("library.decoder").into())
    }

    async fn regmaps(
        &self,
        _cx: &CallContext,
    ) -> Result<
        wire_weaver::shrink_wrap::MaxLen<Vec<sw_library_api::RegmapInfoOwned>, 256>,
        wire_weaver::call::CallError<sw_library_api::LibraryError>,
    > {
        Err(Error::unimplemented("library.regmaps").into())
    }

    async fn regmap(
        &self,
        _cx: &CallContext,
        _id: wire_weaver::shrink_wrap::MaxLen<String, 64>,
        _from: Option<wire_weaver::shrink_wrap::MaxLen<String, 64>>,
    ) -> Result<sw_library_api::RegmapPageOwned, wire_weaver::call::CallError<sw_library_api::LibraryError>> {
        Err(Error::unimplemented("library.regmap").into())
    }
}
