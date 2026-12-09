//! How the timeline writes an act of the Who track (AI-8): its label, its colour by outcome, its tooltip.

use eventfull_view::Texts;
use eventfull_view::card::Mark;
use eventfull_view::decode::{Decoder, Decoders, ItemType, Tooltip};
use std::sync::Arc;
use sw_api_types::{ActViewOwned, Authority, OutcomeOwned};
use sw_items::ITEMS_CRATE;
use sw_items::act::ACT_PATH;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;

/// Colour category of an act that succeeded.
const ACT_OK: u8 = 0;
/// Colour category of an act that failed, timed out or was cancelled.
const ACT_FAILED: u8 = 1;
/// Colour category of an act the gate refused.
const ACT_DENIED: u8 = 2;

/// The decoders of Scopewright's own items: the act of the Who track.
pub fn decoders() -> Decoders {
    let mut decoders = Decoders::default();
    decoders.register(ItemType::new(ITEMS_CRATE, ACT_PATH), Arc::new(ActDecoder));
    decoders
}

/// Reads an act's payload: an [ActViewOwned] in shrink_wrap bytes.
struct ActDecoder;

fn act_of(payload: &[u8]) -> Option<ActViewOwned> {
    ActViewOwned::from_ww_bytes_owned(payload).ok()
}

/// The command's last part: `vbus_cycle` of `devices.PW-1.plug.vbus_cycle`.
fn short(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

fn outcome(outcome: &OutcomeOwned) -> (&'static str, u8) {
    match outcome {
        OutcomeOwned::Ok => ("ok", ACT_OK),
        OutcomeOwned::Failed { .. } => ("failed", ACT_FAILED),
        OutcomeOwned::Denied => ("denied", ACT_DENIED),
        OutcomeOwned::Cancelled => ("cancelled", ACT_FAILED),
        OutcomeOwned::TimedOut => ("timed out", ACT_FAILED),
        OutcomeOwned::Unknown(_) => ("of a later version", ACT_FAILED),
    }
}

impl Decoder for ActDecoder {
    fn labels(&self, payload: &[u8], _flags: u32, _digits: u8, out: &mut Texts) {
        let Some(act) = act_of(payload) else { return };
        let path = act.path.as_str();
        let (said, category) = outcome(&act.outcome);
        if category == ACT_OK {
            out.list_str(path);
        } else {
            out.list_fmt(format_args!("{path}: {said}"));
        }
        out.list_str(short(path));
    }

    fn category(&self, payload: &[u8], _flags: u32) -> Option<u8> {
        act_of(payload).map(|act| outcome(&act.outcome).1)
    }

    fn tooltip(&self, payload: &[u8], _flags: u32, _digits: u8, out: &mut Tooltip) {
        let Some(act) = act_of(payload) else { return };
        let (said, category) = outcome(&act.outcome);
        out.title(format_args!("{}", act.path.as_str()), Mark::Category(category));
        out.row("outcome", format_args!("{said}")).mark(Mark::Category(category));
        if let OutcomeOwned::Failed { error } = &act.outcome {
            out.row("error", format_args!("{}", error.as_str()));
        }
        if let Some(role) = &act.role {
            out.row("device", format_args!("{}", role.0.as_str()));
        }
        out.row("actor", format_args!("{:016x}", act.actor.0));
        match act.via {
            Authority::Policy => out.row("allowed by", format_args!("the policy")),
            Authority::Grant(grant) => out.row("allowed by", format_args!("grant {}", grant.0)),
            Authority::Approval(approval) => out.row("allowed by", format_args!("approval {}", approval.0)),
            Authority::Unknown(_) => out.row("allowed by", format_args!("a rule of a later version")),
        };
        if let Some(approver) = act.approver {
            out.row("approved by", format_args!("{:016x}", approver.0));
        }
        out.row("effects", format_args!("{}", act.effects));
        if !act.args.as_str().is_empty() {
            out.row("arguments", format_args!("{}", act.args.as_str()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{ActorId, Effects, SessionTime, TimeRange};
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_si::Nanos;

    fn payload(outcome: OutcomeOwned) -> Vec<u8> {
        let at = SessionTime::new(Nanos::new(5));
        let act = ActViewOwned {
            span: TimeRange { start: at, end: at },
            actor: ActorId(1),
            approver: None,
            via: Authority::Policy,
            role: None,
            path: MaxLen::new("devices.PW-1.plug.vbus_cycle".to_owned()).expect("short"),
            args: MaxLen::new(String::new()).expect("empty"),
            effects: Effects::ACTUATE,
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
        assert_eq!(labels(&ok), ["devices.PW-1.plug.vbus_cycle", "vbus_cycle"]);
        assert_eq!(ActDecoder.category(&ok, 0), Some(ACT_OK));
        let denied = payload(OutcomeOwned::Denied);
        assert_eq!(labels(&denied)[0], "devices.PW-1.plug.vbus_cycle: denied");
        assert_eq!(ActDecoder.category(&denied, 0), Some(ACT_DENIED));
    }

    #[test]
    fn a_payload_that_is_no_act_draws_no_label() {
        assert!(labels(&[0xff, 0x01]).is_empty());
        assert_eq!(ActDecoder.category(&[], 0), None);
    }
}
