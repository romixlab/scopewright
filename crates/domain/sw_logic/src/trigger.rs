//! A trigger in words, as the recording keeps it and a person reads it.

use sw_items::logic::LOGIC_TRIGGER_MAX;
use ww_logic_analyzer::{ChannelCondition, Condition, Edge, TriggerOwned, TriggerStageOwned};
use ww_si::Index;
use ww_si::units::Channel;

/// `trigger` in words, its channels by the `names` of those captured: `CS falls`, `CS is low and SCK rises, then MOSI is
/// high`. At most [LOGIC_TRIGGER_MAX] bytes, the rest cut.
#[must_use]
pub fn told(trigger: &TriggerOwned, names: &[String]) -> String {
    let mut text = match trigger {
        TriggerOwned::Now => "now".to_owned(),
        TriggerOwned::External { edge } => match edge {
            Edge::Rising => "the trigger input rises".to_owned(),
            Edge::Falling => "the trigger input falls".to_owned(),
            Edge::Any => "the trigger input changes".to_owned(),
        },
        TriggerOwned::Stages(stages) => stages.iter().map(|step| stage(step, names)).collect::<Vec<_>>().join(", then "),
        _ => "a trigger of a newer version".to_owned(),
    };
    text.truncate(text.floor_char_boundary(LOGIC_TRIGGER_MAX));
    text
}

fn stage(stage: &TriggerStageOwned, names: &[String]) -> String {
    let name = |channel: Index<Channel, u8>| name(channel, names);
    match stage {
        TriggerStageOwned::Pattern(conditions) => conditions.iter().map(|met| condition(met, names)).collect::<Vec<_>>().join(" and "),
        TriggerStageOwned::UartByte { channel, value, mask, .. } => {
            format!("{} receives the byte {}", name(*channel), masked(*value, *mask))
        }
        TriggerStageOwned::I2cAddress { scl, sda, address, read } => {
            let way = match read {
                Some(true) => "a read of",
                Some(false) => "a write to",
                None => "a call to",
            };
            format!("{way} {address:?} on {} and {}", name(*scl), name(*sda))
        }
        TriggerStageOwned::SpiFirstByte { cs, data, value, mask, .. } => {
            format!("{} begins with {} after {} falls", name(*data), masked(*value, *mask), name(*cs))
        }
        _ => "a step of a newer version".to_owned(),
    }
}

fn condition(met: &ChannelCondition, names: &[String]) -> String {
    let what = match met.when {
        Condition::Low => "is low",
        Condition::High => "is high",
        Condition::Rising => "rises",
        Condition::Falling => "falls",
        Condition::AnyEdge => "changes",
        _ => "does something of a newer version",
    };
    format!("{} {what}", name(met.channel, names))
}

fn name(place: Index<Channel, u8>, names: &[String]) -> String {
    names.get(usize::from(place.get())).cloned().unwrap_or_else(|| format!("channel {}", place.get()))
}

/// `value` in hex, with the bits that count where not all do: `0x9F`, `0x90 under 0xF0`.
fn masked(value: u8, mask: u8) -> String {
    if mask == u8::MAX {
        format!("0x{value:02X}")
    } else {
        format!("0x{value:02X} under 0x{mask:02X}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;

    #[test]
    fn a_trigger_is_told_by_the_names_of_the_channels() {
        let names = ["CS".to_owned(), "SCK".to_owned()];
        let met = |channel, when| ChannelCondition { channel: Index::new(channel), when };
        let step = |met: Vec<ChannelCondition>| TriggerStageOwned::Pattern(MaxLen::new(met).unwrap());
        let stages = vec![
            step(vec![met(0, Condition::Low), met(1, Condition::Rising)]),
            step(vec![met(2, Condition::High)]),
        ];
        let trigger = TriggerOwned::Stages(MaxLen::new(stages).unwrap());
        assert_eq!(told(&trigger, &names), "CS is low and SCK rises, then channel 2 is high");
        assert_eq!(told(&TriggerOwned::Now, &names), "now");
        assert_eq!((masked(0x9F, 0xFF), masked(0x90, 0xF0)), ("0x9F".to_owned(), "0x90 under 0xF0".to_owned()));
    }
}
