//! The calls a session makes on the buses of its devices, each written on the bus's track with what came back: a transaction
//! on an I2C bus (I2C-2), the transfers of a call on an SPI bus (SPI-3).

use crate::state::Session;
use std::collections::BTreeMap;
use std::sync::Mutex;
use sw_api_types::{SessionTime, TimeRange};
use sw_i2c::Answered;
use sw_session::BusItem;
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use sw_spi::Does;
use wire_weaver::by_path::{PathAnswer, PathOp};
use wire_weaver::call::Error;
use ww_self::ApiBundleOwned;
use ww_si::units::Bit;
use ww_si::{Count, Nanos};

/// The size of a word on each SPI bus of a device, by the bus's path, as the last `configure` through the app set it. A bus
/// is not asked for it, as only a change of its configuration tells it.
#[derive(Debug, Default)]
pub(crate) struct SpiWords(Mutex<BTreeMap<String, Count<Bit, u8>>>);

impl SpiWords {
    fn of(&self, bus: &str) -> Count<Bit, u8> {
        locked(&self.0).get(bus).copied().unwrap_or(sw_spi::BYTE_WORD)
    }
}

/// A call on a bus of a device, with the bytes of its arguments.
pub(crate) enum BusCall {
    I2c(sw_i2c::BusCall, Vec<u8>),
    Spi(sw_spi::BusCall, Vec<u8>),
}

impl BusCall {
    /// The call that `op` at `path` of `api` makes on a bus; `None` for anything else.
    pub(crate) fn of(api: &ApiBundleOwned, path: &[u32], op: &PathOp) -> Option<Self> {
        let PathOp::Call(args) = op.innermost() else { return None };
        if let Some(call) = sw_i2c::bus_call(api, path) {
            return Some(Self::I2c(call, args.clone()));
        }
        Some(Self::Spi(sw_spi::bus_call(api, path)?, args.clone()))
    }

    /// Writes the call, which the device of `role` answered with `answer` over `sent..answered`, on its bus's track. One whose
    /// bytes are no call of its method is left off, and a `configure` only tells `words` the size of a word.
    pub(crate) fn transcribe(
        self,
        session: &Session,
        (role, words): (&str, &SpiWords),
        answer: &Result<PathAnswer, Error>,
        (sent, answered): (SessionTime, SessionTime),
    ) {
        let error;
        let answer = match answer {
            Ok(PathAnswer::Bytes(bytes)) => Ok(bytes.as_slice()),
            Ok(PathAnswer::Stream { .. } | PathAnswer::Positioned { .. } | PathAnswer::Observed(_) | PathAnswer::Api(_)) => return,
            Err(e) => {
                error = e.to_string();
                Err(error.as_str())
            }
        };
        let range = TimeRange::new(sent, answered.max(sent)).expect("a span that ends at or after its start");
        let (start, end) = (Nanos::new(sent.raw()), Nanos::new(answered.max(sent).raw()));
        match self {
            Self::I2c(call, args) => {
                let answer = answer.map_or_else(Answered::Failed, Answered::Bytes);
                if let Some(item) = sw_i2c::transcribe(call.method, &args, &answer, start, end) {
                    session.record_call(&item, (role, &call.bus), range);
                }
            }
            Self::Spi(call, args) => match call.does {
                Does::Moves(method) => {
                    let word = words.of(&call.bus);
                    for item in sw_spi::transcribe((method, &args), word, answer, (start, end)).unwrap_or_default() {
                        session.record_call(&item, (role, &call.bus), range);
                    }
                }
                Does::Configures => {
                    if let Some(word) = answer.ok().and_then(sw_spi::word_of) {
                        locked(&words.0).insert(call.bus, word);
                    }
                }
            },
        }
    }
}

impl Session {
    /// Writes `call`, made on the bus `bus` of the device of `role` over `span`, on that bus's track.
    fn record_call(&self, call: &impl BusItem, (role, bus): (&str, &str), span: TimeRange) {
        match self.change_tapes(|tapes| tapes.record_call(call, role, bus)) {
            Ok(track) => self.note(ChangeKind::Items { track, range: span, added: Count::new(1) }),
            Err(error) => self.unrecorded(&error),
        }
    }
}
