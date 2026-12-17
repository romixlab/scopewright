//! How the timeline writes an act of the Who track (AI-8): its label, its colour by outcome, its tooltip.

use crate::burst::BurstDecoder;
use crate::i2c::I2cCallDecoder;
use crate::uart::{CHUNK_CRATE, CHUNK_PATH, RxChunkDecoder};
use eventfull_view::Texts;
use eventfull_view::card::Mark;
use eventfull_view::decode::{Decoder, Decoders, ItemType, Tooltip};
use std::sync::Arc;
use sw_capture::{BURST_CRATE, BURST_PATH};
use sw_items::ITEMS_CRATE;
use sw_items::act::{ACT_PATH, ActOwned, OutcomeOwned};
use sw_items::i2c::I2C_CALL_PATH;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;

/// Colour category of an act that succeeded.
const ACT_OK: u8 = 0;
/// Colour category of an act that failed, timed out or was cancelled.
const ACT_FAILED: u8 = 1;
/// Colour category of an act the gate refused.
const ACT_DENIED: u8 = 2;

/// The decoders of Scopewright's own items, the act of the Who track and the transaction of a bus's I2C track, of a
/// UART's received chunk, and of a burst of a bursts track.
pub fn decoders() -> Decoders {
    let mut decoders = Decoders::default();
    decoders.register(ItemType::new(ITEMS_CRATE, ACT_PATH), Arc::new(ActDecoder));
    decoders.register(ItemType::new(ITEMS_CRATE, I2C_CALL_PATH), Arc::new(I2cCallDecoder));
    decoders.register(ItemType::new(CHUNK_CRATE, CHUNK_PATH), Arc::new(RxChunkDecoder));
    decoders.register(ItemType::new(BURST_CRATE, BURST_PATH), Arc::new(BurstDecoder));
    decoders
}

/// Reads an act's payload: an [ActOwned] in shrink_wrap bytes, as the Who track stores it.
struct ActDecoder;

fn act_of(payload: &[u8]) -> Option<ActOwned> {
    ActOwned::from_ww_bytes_owned(payload).ok()
}

/// The command's last part: `vbus_cycle` of `devices.pw0.plug.vbus_cycle`.
fn short(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

fn category_of(outcome: &OutcomeOwned) -> u8 {
    match outcome {
        OutcomeOwned::Ok => ACT_OK,
        OutcomeOwned::Denied => ACT_DENIED,
        OutcomeOwned::Failed { .. } | OutcomeOwned::Cancelled | OutcomeOwned::TimedOut | OutcomeOwned::Unknown(_) => ACT_FAILED,
    }
}

impl Decoder for ActDecoder {
    fn labels(&self, payload: &[u8], _flags: u32, _digits: u8, out: &mut Texts) {
        let Some(act) = act_of(payload) else { return };
        out.list_str(&act.line());
        out.list_str(short(act.path.as_str()));
    }

    fn category(&self, payload: &[u8], _flags: u32) -> Option<u8> {
        act_of(payload).map(|act| category_of(&act.outcome))
    }

    fn tooltip(&self, payload: &[u8], _flags: u32, _digits: u8, out: &mut Tooltip) {
        let Some(act) = act_of(payload) else { return };
        out.title(format_args!("{}", act.path.as_str()), Mark::Category(category_of(&act.outcome)));
        for (name, text) in act.facts() {
            let row = out.row(name, format_args!("{text}"));
            if name == "outcome" {
                row.mark(Mark::Category(category_of(&act.outcome)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{ActorId, Effects};
    use sw_items::act::Authority;
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_si::Nanos;

    fn payload(outcome: OutcomeOwned) -> Vec<u8> {
        let act = ActOwned {
            start: Nanos::new(5),
            end: Nanos::new(5),
            actor: ActorId(1),
            approver: None,
            via: Authority::Policy,
            role: None,
            path: MaxLen::new("devices.pw0.plug.vbus_cycle".to_owned()).expect("short"),
            args: MaxLen::new(String::new()).expect("empty"),
            effects: sw_items::act::Effects(Effects::ACTUATE.0),
            outcome,
        };
        act.to_ww_bytes_owned().expect("the act encodes")
    }

    fn labels(payload: &[u8]) -> Vec<String> {
        let mut texts = Texts::default();
        let start = texts.list_start();
        ActDecoder.labels(payload, 0, 3, &mut texts);
        texts.list(texts.list_since(start)).map(str::to_owned).collect()
    }

    #[test]
    fn an_act_is_labelled_by_its_command_and_coloured_by_its_outcome() {
        let ok = payload(OutcomeOwned::Ok);
        assert_eq!(labels(&ok), ["devices.pw0.plug.vbus_cycle", "vbus_cycle"]);
        assert_eq!(ActDecoder.category(&ok, 0), Some(ACT_OK));
        let denied = payload(OutcomeOwned::Denied);
        assert_eq!(labels(&denied)[0], "devices.pw0.plug.vbus_cycle: denied");
        assert_eq!(ActDecoder.category(&denied, 0), Some(ACT_DENIED));
    }

    #[test]
    fn a_payload_that_is_no_act_draws_no_label() {
        assert!(labels(&[0xff, 0x01]).is_empty());
        assert_eq!(ActDecoder.category(&[], 0), None);
    }
}
