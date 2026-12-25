//! `session.inputs`: the sources that are inputs, their level without a recording, and what their next recording records
//! at.

use crate::{InputFormat, InputInfo, InputMode, READINGS_SOURCES_MAX, SOURCES_MAX, SessionError, SourceReading, WhenBack};
use sw_api_types::SourceRef;
use ww_api::prelude::*;
use ww_si::Millis;

/// The inputs of the caller's session: those of its sources that give samples, values or items.
#[ww_trait(local = "Inputs")]
pub trait InputsApi {
    /// What each input is (REC-17): its state, its users, its scale, its rates and bits. A source of
    /// `session.sources.list` that is missing here is a property or a state, or its device has not told yet.
    #[effect(read)]
    fn list() -> Result<MaxLen<RefVec<'i, InputInfo<'i>>, SOURCES_MAX>, SessionError>;

    /// The levels of `sources` without recording them (REC-16), each a [SourceReading](crate::SourceReading): one per
    /// source every `every`, from [READING_MIN](crate::READING_MIN) to [READING_MAX](crate::READING_MAX). Opens the
    /// inputs nobody reads yet and closes them once their last reader is gone; an input that records is read as it
    /// records. One another program uses is told as held, unless `take_over` takes it. The stream ends with its reader.
    /// A sound card that is closed is connected as the stream starts, and not again once somebody disconnects it. A
    /// sound card the system shares is listened to
    /// together with the other programs, also with `take_over`.
    #[effect(actuate)]
    #[stream(SourceReading)]
    fn readings(
        sources: MaxLen<RefVec<'i, SourceRef<'i>>, READINGS_SOURCES_MAX>,
        every: Millis<u32>,
        take_over: bool,
    ) -> Result<(), SessionError>;

    /// The level of `source` over the next `over`, for a caller that follows no stream (REC-16). Opens the input where
    /// nobody reads it, and closes it again. Refused with [SessionError::InUse] while another program uses it.
    #[effect(actuate)]
    fn reading(source: SourceRef<'i>, over: Millis<u32>) -> Result<SourceReading<'i>, SessionError>;

    /// Sets what the next recordings of `source` record at (REC-17): one of the choices `list` tells. Kept with the
    /// source's device. Refused with [SessionError::Records] while it records.
    #[effect(edit)]
    fn set_format(source: SourceRef<'i>, format: InputFormat) -> Result<(), SessionError>;

    /// Sets what happens when the device of `source` is unplugged while it records and comes back (REC-19). `Wait` also
    /// ends a wait that runs. It holds until the next recording of the device starts: that one goes on by itself again.
    #[effect(edit)]
    fn when_back(source: SourceRef<'i>, then: WhenBack) -> Result<(), SessionError>;

    /// Sets how the next recordings of `source` use it (REC-23): alone, or shared with other programs where `list`
    /// tells its `sharing`. Kept with the source's device. Refused with [SessionError::Records] while it records, and
    /// with [SessionError::NoReading] where it does not offer `mode`.
    #[effect(edit)]
    fn set_mode(source: SourceRef<'i>, mode: InputMode) -> Result<(), SessionError>;

    /// Asks `source` for its rates and bits, which `list` tells from then on, where it `asks_rates`. Opens a sound card
    /// alone for a moment. Refused with [SessionError::InUse] while another program uses it.
    #[effect(actuate)]
    fn ask_rates(source: SourceRef<'i>) -> Result<(), SessionError>;
}

#[cfg(feature = "local")]
pub use crate::local::{Inputs, InputsDyn};
