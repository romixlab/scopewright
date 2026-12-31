//! The calls a session makes on the buses of its devices, each written on the bus's track with what came back (I2C-2).

use crate::state::Session;
use sw_api_types::{SessionTime, TimeRange};
use sw_i2c::{Answered, BusCall};
use sw_items::i2c::I2cCallOwned;
use sw_session_api::ChangeKind;
use wire_weaver::by_path::PathAnswer;
use wire_weaver::call::Error;
use ww_si::Nanos;

/// Writes the I2C call `call` of the device of `role`, with the argument bytes `args`, answered as `answer` over
/// `sent..answered`, on its bus's track; a call whose bytes are no call of its method is left off.
pub(crate) fn transcribe(
    session: &Session,
    (role, call): (&str, BusCall),
    args: &[u8],
    answer: &Result<PathAnswer, Error>,
    (sent, answered): (SessionTime, SessionTime),
) {
    let error;
    let answer = match answer {
        Ok(PathAnswer::Bytes(bytes)) => Answered::Bytes(bytes),
        Ok(PathAnswer::Stream { .. } | PathAnswer::Positioned { .. } | PathAnswer::Observed(_) | PathAnswer::Api(_)) => return,
        Err(e) => {
            error = e.to_string();
            Answered::Failed(&error)
        }
    };
    let (start, end) = (Nanos::new(sent.raw()), Nanos::new(answered.raw()));
    let Some(item) = sw_i2c::transcribe(call.method, args, &answer, start, end) else {
        return;
    };
    let span = TimeRange::new(sent, answered.max(sent)).expect("a span that ends at or after its start");
    session.record_i2c(&item, (role, &call.bus), span);
}

impl Session {
    /// Writes `call`, made on the bus `bus` of the device of `role` over `span`, on that bus's I2C track (I2C-2).
    pub(crate) fn record_i2c(&self, call: &I2cCallOwned, (role, bus): (&str, &str), span: TimeRange) {
        match self.change_tapes(|tapes| tapes.record_i2c(call, role, bus)) {
            Ok(track) => self.note(ChangeKind::Items { track, range: span, added: ww_si::Count::new(1) }),
            Err(error) => self.unrecorded(&error),
        }
    }
}
