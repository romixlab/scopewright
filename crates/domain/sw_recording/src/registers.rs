//! `session.inputs.watch_register` and `unwatch`: a register read on a timer, recorded as a source (I2C-6).

use sw_api_types::SourceRefOwned;
use sw_session_api::SessionError;
use sw_session_host::refused_unbuilt;
use wire_weaver::call::CallError;

// The limits of the command are those of the bus's file, so a timer that ran can be kept in it.
const _: () = {
    use sw_i2c::bench;
    use sw_session_api::{WATCH_EVERY_MAX, WATCH_EVERY_MIN, WATCH_NAME_MAX, WATCHES_MAX};
    assert!(bench::TIMERS_MAX == WATCHES_MAX, "as many timers");
    assert!(bench::EVERY_MIN.get() == WATCH_EVERY_MIN.get(), "the same shortest time");
    assert!(bench::EVERY_MAX.get() == WATCH_EVERY_MAX.get(), "the same longest time");
    assert!(sw_regmap::NAME_MAX == WATCH_NAME_MAX, "the same longest name");
};

/// Starts the reads of a register.
pub(crate) fn watch() -> Result<SourceRefOwned, CallError<SessionError>> {
    refused_unbuilt!("session.inputs.watch_register", Some("`i2c_read` on the bus itself reads a register once."))
}

/// Stops the reads of a register.
pub(crate) fn unwatch() -> Result<(), CallError<SessionError>> {
    refused_unbuilt!("session.inputs.unwatch", None)
}
