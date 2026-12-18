//! `session.sources.list`: the sources the caller's session reads, and the decoders attached to them.

use crate::{Attached, AttachmentId, DECODER_ID_MAX, DECODER_INPUTS_MAX, DecoderParams, SOURCES_MAX, SessionError, SourceInfo};
use sw_api_types::SourceRef;
use ww_api::prelude::*;

/// The sources the caller's session reads and the decoders attached to them.
#[ww_trait(local = "Sources")]
pub trait SourcesApi {
    /// The session's sources, at most [SOURCES_MAX].
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, SourceInfo<'i>>, SOURCES_MAX>, SessionError>;

    /// Attaches a decoder to sources; decoding stored data runs as a job.
    #[effect(edit, job)]
    fn attach_decoder(
        decoder: MaxLen<&'i str, DECODER_ID_MAX>,
        inputs: MaxLen<RefVec<'i, SourceRef<'i>>, DECODER_INPUTS_MAX>,
        params: DecoderParams<'i>,
    ) -> Result<Attached, SessionError>;

    /// Detaches a decoder and drops the tracks it made.
    #[effect(edit)]
    fn detach_decoder(attachment: AttachmentId) -> Result<(), SessionError>;
}

#[cfg(feature = "local")]
pub use crate::local::{Sources, SourcesDyn};
