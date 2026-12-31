//! A mark of a capture as a person and an agent read it (LA-1): what was captured and how, or that it triggered there.

use sw_describe::{Decimals, Describe, Description, FieldDef, FieldValue, Holds, ItemKind};
use sw_items::ITEMS_CRATE;
use sw_items::logic::{LOGIC_MARK_PATH, LogicMarkOwned, LogicTakeOwned, LogicWayOwned, LogicWhatOwned};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;

/// The fields, and what each means.
const MEANINGS: [(&str, &str); 4] = [
    ("lines", "The names of the captured channels, in the order of the lane's rows."),
    ("trigger", "What the capture waited for."),
    ("rate", "The samples a second the device set, which may differ from those asked for."),
    ("samples", "How many samples of each channel the capture has."),
];

/// Class of a capture that is all that was asked for.
const TAKE_WHOLE: u8 = 0;
/// Class of a capture that is not.
const TAKE_SHORT: u8 = 1;
/// Class of the place of the trigger.
const TRIGGER: u8 = 2;

/// The fields of a mark.
const FIELDS: &[FieldDef] = &[
    FieldDef::text("lines"),
    FieldDef::text("trigger"),
    FieldDef::number("rate", "Hz"),
    FieldDef::integer("samples", ""),
];

/// Tells a [LogicMarkOwned] in shrink_wrap bytes, as the track "Capture" stores it.
#[derive(Clone, Copy, Debug, Default)]
pub struct MarkDescriber;

impl Describe for MarkDescriber {
    fn kind(&self) -> ItemKind {
        ItemKind { krate: ITEMS_CRATE, path: LOGIC_MARK_PATH }
    }

    fn fields(&self) -> Option<&'static [FieldDef]> {
        Some(FIELDS)
    }

    fn holds(&self) -> Option<Holds> {
        Some(Holds {
            text: "captures",
            hover: "Each capture of a logic analyzer over the time its samples cover, and the sample that triggered it.",
        })
    }

    fn describe(&self, payload: &[u8], _flags: u32, _digits: u8) -> Option<Description> {
        let mark = LogicMarkOwned::from_ww_bytes_owned(payload).ok()?;
        match &mark.what {
            LogicWhatOwned::Taken(take) => Some(taken(take)),
            LogicWhatOwned::Triggered => {
                let told = Description::new("Triggered here".to_owned(), "trigger".to_owned(), TRIGGER);
                Some(told.like("trigger".to_owned()))
            }
            _ => None,
        }
    }

    fn about(&self, name: &str) -> Option<&str> {
        sw_describe::meaning(&MEANINGS, name)
    }
}

fn taken(take: &LogicTakeOwned) -> Description {
    let names: Vec<&str> = take.lines.iter().map(|line| line.name.as_str()).collect();
    let names = names.join(", ");
    let class = if take.ended.is_some() { TAKE_SHORT } else { TAKE_WHOLE };
    let line = format!("{names} at {} MHz, {} samples", take.rate.to_f64_in(ww_si::Prefix::Mega), take.samples.get());
    let told = Description::new(line, format!("{} samples", take.samples.get()), class);
    let mut told = told.titled("Capture".to_owned()).like("capture".to_owned());
    told.row("lines", names.clone()).main();
    told.text("lines", names);
    match &take.way {
        LogicWayOwned::Capture { trigger, .. } => {
            told.row("trigger", trigger.as_str().to_owned()).main();
            told.text("trigger", trigger.as_str().to_owned());
        }
        LogicWayOwned::Stream => {
            told.row("way", "streamed until it was stopped".to_owned()).main();
        }
        _ => {}
    }
    if let Some(ended) = &take.ended {
        told.row("short", ended.as_str().to_owned()).mark().main();
    }
    let rate = FieldValue::Number { value: take.rate.to_f64(), unit: "Hz".into() };
    told.measured("rate", rate, Decimals::Places(0)).key();
    if let Ok(value) = i64::try_from(take.samples.get()) {
        told.measured("samples", FieldValue::Integer { value, unit: "".into() }, Decimals::Places(0)).key();
    }
    told
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_items::logic::LogicLineOwned;
    use ww_api::prelude::MaxLen;
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    use ww_si::{Count, Hertz, Index, Nanos};

    fn told(what: LogicWhatOwned) -> Description {
        let mark = LogicMarkOwned { start: Nanos::new(0), end: Nanos::new(10), what };
        let payload = mark.to_ww_bytes_owned().expect("the mark encodes");
        MarkDescriber.describe(&payload, 0, 3).expect("a mark")
    }

    #[test]
    fn a_capture_is_told_by_its_lines_rate_and_trigger() {
        let line = |channel, name: &str| LogicLineOwned {
            channel: Index::new(channel),
            name: MaxLen::new(name.to_owned()).unwrap(),
        };
        let told_take = told(LogicWhatOwned::Taken(LogicTakeOwned {
            way: LogicWayOwned::Capture {
                samples: Count::new(100),
                pre_trigger: Count::new(10),
                trigger: MaxLen::new("CS falls".to_owned()).unwrap(),
            },
            lines: MaxLen::new(vec![line(0, "CS"), line(1, "SCK")]).unwrap(),
            rate_asked: Hertz::mega(10_u32),
            rate: Hertz::mega(10_u32),
            threshold: None,
            samples: Count::new(100),
            ended: None,
        }));
        assert_eq!((told_take.line.as_str(), told_take.class), ("CS, SCK at 10 MHz, 100 samples", TAKE_WHOLE));
        assert!(told_take.rows().iter().any(|row| row.text == "CS falls"));
        assert_eq!(told(LogicWhatOwned::Triggered).line, "Triggered here");
        assert!(MarkDescriber.describe(&[], 0, 3).is_none(), "no bytes are no mark");
    }
}
