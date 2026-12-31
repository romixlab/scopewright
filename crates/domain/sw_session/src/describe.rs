//! An act of the Who track as a person and an agent read it (AI-8, AI-20): its command, its class by outcome, who
//! acted and on what authority.

use sw_describe::{Describe, Description, FieldDef, Holds, ItemKind, Tone};
use sw_item_text::ItemText;
use sw_items::ITEMS_CRATE;
use sw_items::act::{ACT_PATH, ActOwned, OutcomeOwned};
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned as _;

/// Class of an act that succeeded.
pub(crate) const ACT_OK: u8 = 0;
/// Class of an act that failed, timed out or was cancelled.
pub(crate) const ACT_FAILED: u8 = 1;
/// Class of an act the gate refused.
pub(crate) const ACT_DENIED: u8 = 2;

/// The fields of an act: its command, then those of [ItemText::facts].
const FIELDS: &[FieldDef] = &[
    FieldDef::text("path"),
    FieldDef::text("outcome"),
    FieldDef::text("error"),
    FieldDef::text("device"),
    FieldDef::text("actor"),
    FieldDef::text("allowed by"),
    FieldDef::text("approved by"),
    FieldDef::text("effects"),
    FieldDef::text("arguments"),
];

/// Tells an [ActOwned] in shrink_wrap bytes, as the Who track stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct ActDescriber;

/// The command's last part: `vbus_cycle` of `devices.pw0.plug.vbus_cycle`.
fn short(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

fn class_of(outcome: &OutcomeOwned) -> u8 {
    match outcome {
        OutcomeOwned::Ok => ACT_OK,
        OutcomeOwned::Denied => ACT_DENIED,
        OutcomeOwned::Failed { .. } | OutcomeOwned::Cancelled | OutcomeOwned::TimedOut | OutcomeOwned::Unknown(_) => ACT_FAILED,
    }
}

/// How `outcome` reads: a refusal and a failure are trouble, a cancelled act is none.
fn tone_of(outcome: &OutcomeOwned) -> Tone {
    match outcome {
        OutcomeOwned::Ok => Tone::Plain,
        OutcomeOwned::Cancelled | OutcomeOwned::Unknown(_) => Tone::Warn,
        OutcomeOwned::Denied | OutcomeOwned::Failed { .. } | OutcomeOwned::TimedOut => Tone::Error,
    }
}

impl Describe for ActDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: ACT_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "commands to hardware",
            hover: "Each act of this actor on hardware: what it asked for, when, and what came of it.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let act = ActOwned::from_ww_bytes_owned(payload).ok()?;
        let path = act.path.as_str();
        let label = short(path).to_owned();
        let told = Description::new(act.line(), label.clone(), class_of(&act.outcome));
        let mut told = told.titled(path.to_owned()).like(label);
        told.text("path", path.to_owned());
        for (name, text) in act.facts() {
            let row = told.row(name, text.clone());
            match name {
                "outcome" => row.mark().outcome(tone_of(&act.outcome)),
                "error" | "actor" | "arguments" => row.main(),
                _ => row,
            };
            told.text(name, text);
        }
        Some(told)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::{ActorId, Effects};
    use sw_describe::Place;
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

    #[test]
    fn an_act_is_told_by_its_command_and_classed_by_its_outcome() {
        let ok = ActDescriber.describe(&payload(OutcomeOwned::Ok), 0, 3).expect("an act");
        assert_eq!(
            (ok.line.as_str(), ok.short.as_str(), ok.class),
            ("devices.pw0.plug.vbus_cycle", "vbus_cycle", ACT_OK)
        );
        let denied = ActDescriber.describe(&payload(OutcomeOwned::Denied), 0, 3).expect("an act");
        assert_eq!((denied.line.as_str(), denied.class), ("devices.pw0.plug.vbus_cycle: denied", ACT_DENIED));
        assert!(denied.rows().iter().any(|row| row.name == "outcome" && row.marked), "{denied:?}");
        assert_eq!(denied.title.as_deref(), Some("devices.pw0.plug.vbus_cycle"), "the outcome stands beside it");
        assert_eq!(denied.fields().first().map(|field| &*field.name), Some("path"), "an agent reads the path first");
    }

    #[test]
    fn an_outcome_reads_as_trouble_only_when_it_is() {
        let tone = |outcome| {
            let told = ActDescriber.describe(&payload(outcome), 0, 3).expect("an act");
            told.rows().iter().find(|row| row.name == "outcome").map(|row| row.place)
        };
        assert_eq!(tone(OutcomeOwned::Ok), Some(Place::Key(Tone::Plain)));
        assert_eq!(tone(OutcomeOwned::Cancelled), Some(Place::Key(Tone::Warn)));
        assert_eq!(tone(OutcomeOwned::Denied), Some(Place::Key(Tone::Error)));
    }

    #[test]
    fn a_payload_that_is_no_act_is_told_as_none() {
        assert!(ActDescriber.describe(&[0xff, 0x01], 0, 3).is_none());
    }

    #[test]
    fn it_declares_every_field_it_tells() {
        let told = ActDescriber.describe(&payload(OutcomeOwned::Denied), 0, 3).expect("an act");
        assert!(told.fields().iter().all(|field| FIELDS.iter().any(|def| def.takes(field))), "{told:?}");
    }
}
