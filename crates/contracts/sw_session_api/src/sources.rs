//! `session.sources`: the sources the caller's session reads, and the decoders attached to them.

use crate::{
    Attached, AttachmentId, DECODER_ID_MAX, DECODER_INPUTS_MAX, DECODER_LINES_MAX, DELAYS_MAX, DecodeRate, DecoderParams, LineWire,
    MISSING_MAX, MissingSources, SOURCES_MAX, SessionError, SourceDelay, SourceInfo, TakeLayout,
};
use sw_api_types::SourceRef;
use ww_api::prelude::*;

/// The sources the caller's session reads and the decoders attached to them.
#[ww_trait(local = "Sources")]
pub trait SourcesApi {
    /// The session's sources, at most [SOURCES_MAX].
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, SourceInfo<'i>>, SOURCES_MAX>, SessionError>;

    /// The devices under a role, and the parts of them, that have no sources in [list](Self::list), each with why, at
    /// most [MISSING_MAX]. Empty when every device tells its sources.
    #[effect(read)]
    fn missing() -> Result<MaxLen<RefVec<'i, MissingSources<'i>>, MISSING_MAX>, SessionError>;

    /// Lays out the next recordings of `source`, one of several channels such as a sound card's input: its channels on one track or a track each, some
    /// left out, on the last recording's tracks or new ones. Kept with the source's device, by its key.
    ///
    /// # Errors
    ///
    /// [SessionError::NoChannels] for a source without channels, [SessionError::NoChannelOn] when no channel is left.
    #[effect(edit)]
    fn lay_out(source: SourceRef<'i>, layout: TakeLayout<'i>) -> Result<(), SessionError>;

    /// Attaches a decoder to sources; decoding stored data runs as a job. An output of an attached decoder is a source too:
    /// what reads it starts anew when that decoder does, and says so when it is detached.
    #[effect(edit, job)]
    fn attach_decoder(
        decoder: MaxLen<&'i str, DECODER_ID_MAX>,
        inputs: MaxLen<RefVec<'i, SourceRef<'i>>, DECODER_INPUTS_MAX>,
        params: DecoderParams<'i>,
    ) -> Result<Attached, SessionError>;

    /// Attaches a decoder of lines, such as `spi`, to channels of digital lanes: of one source or of several, each line at
    /// most once; decoding stored data runs as a job. It is detached as any other decoder. `library.decoder` lists the
    /// lines, and which of them may be missing.
    ///
    /// # Errors
    ///
    /// [SessionError::WrongParams] for parameters of another decoder; an invalid argument, with the reason, for a line the
    /// decoder lacks, one named twice or missing, and a channel the lane does not have.
    #[effect(edit, job)]
    fn attach_lines(
        decoder: MaxLen<&'i str, DECODER_ID_MAX>,
        lines: MaxLen<RefVec<'i, LineWire<'i>>, DECODER_LINES_MAX>,
        params: DecoderParams<'i>,
    ) -> Result<Attached, SessionError>;

    /// Detaches a decoder and drops the tracks it made.
    #[effect(edit)]
    fn detach_decoder(attachment: AttachmentId) -> Result<(), SessionError>;

    /// How fast attached decoder `attachment` decodes, over the last second (DEC-6).
    #[effect(read)]
    fn decoder_rate(attachment: AttachmentId) -> Result<DecodeRate, SessionError>;

    /// How far what is drawn of each source is behind, with its parts, over the last 10 s (REC-26): of those that record
    /// and those an open panel shows live, at most [DELAYS_MAX]. A source of which nothing came lately is not among them.
    #[effect(read)]
    fn delays() -> Result<MaxLen<RefVec<'i, SourceDelay<'i>>, DELAYS_MAX>, SessionError>;
}

#[cfg(feature = "local")]
pub use crate::local::{Sources, SourcesDyn};
