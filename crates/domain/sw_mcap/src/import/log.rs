//! Log lines, as Foxglove's `foxglove.Log` and ROS 2's `rcl_interfaces/msg/Log` have them.

use super::items::Lane;
use super::topic::{Counts, cut};
use crate::decode::{Decoder, Fault, Leaf, Sink};
use sw_items::script::{FieldValueOwned, NAME_MAX, ScriptFieldOwned, ScriptItemOwned, TEXT_MAX, TITLE_MAX, Verdict};
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// The levels of Foxglove, by their numbers.
const FOXGLOVE: [(i64, &str); 6] = [
    (0, "UNKNOWN"),
    (1, "DEBUG"),
    (2, "INFO"),
    (3, "WARNING"),
    (4, "ERROR"),
    (5, "FATAL"),
];
/// The levels of ROS 2, by their numbers.
const ROS: [(i64, &str); 5] = [(10, "DEBUG"), (20, "INFO"), (30, "WARN"), (40, "ERROR"), (50, "FATAL")];

/// Which log lines the messages of the type `schema` are.
pub(super) fn levels(schema: &str) -> Option<&'static [(i64, &'static str)]> {
    match schema {
        "foxglove.Log" => Some(&FOXGLOVE),
        "rcl_interfaces/msg/Log" => Some(&ROS),
        _ => None,
    }
}

/// A topic of log lines.
#[derive(Debug)]
pub(super) struct Log {
    pub(super) lane: Lane,
    pub(super) levels: &'static [(i64, &'static str)],
}

/// The parts of a line.
#[derive(Debug, Default)]
struct Line {
    level: Option<i64>,
    message: String,
    name: String,
    file: String,
    line: Option<i64>,
}

impl Sink for Line {
    fn leaf(&mut self, path: &str, leaf: Leaf<'_>) {
        let whole = match leaf {
            Leaf::Whole(number) => i64::try_from(number).ok(),
            Leaf::Named(number, _) => Some(number),
            _ => None,
        };
        match (path, leaf) {
            ("level", _) => self.level = whole,
            ("line", _) => self.line = whole,
            ("message" | "msg", Leaf::Text(text)) => text.clone_into(&mut self.message),
            ("name", Leaf::Text(text)) => text.clone_into(&mut self.name),
            ("file", Leaf::Text(text)) => text.clone_into(&mut self.file),
            _ => {}
        }
    }

    fn long(&mut self, _path: &str, _length: Count<Item, u64>) {}
}

impl Log {
    /// Writes the line `data` at `at`.
    pub(super) fn put(&mut self, decoder: &Decoder, (at, data): (Nanos<i64>, &[u8]), counts: &mut Counts) -> Result<(), Fault> {
        let mut line = Line::default();
        decoder.decode(data, &mut line)?;
        let item = self.item(&line, counts).to_ww_bytes_owned().expect("an item encodes into a growing buffer");
        self.lane.instant(at, &item, &mut counts.late);
        Ok(())
    }

    /// `line` as an item: its message is the title, and whole among the values.
    fn item(&self, line: &Line, counts: &mut Counts) -> ScriptItemOwned {
        let number = line.level.unwrap_or(0);
        let known = self.levels.iter().find(|(level, _)| *level == number);
        let level = known.map_or_else(|| number.to_string(), |(_, name)| (*name).to_owned());
        let title = line.message.get(..line.message.floor_char_boundary(TITLE_MAX)).unwrap_or_default();
        let mut values = Vec::new();
        for (name, text) in [
            ("level", &level),
            ("message", &line.message),
            ("name", &line.name),
            ("file", &line.file),
        ] {
            if !text.is_empty() {
                let text = MaxLen::new(cut::<TEXT_MAX>(text, counts).to_owned()).expect("it is cut to the most");
                values.push(field(name, FieldValueOwned::Text(text)));
            }
        }
        // 0 is what a writer leaves who knows none
        if let Some(value) = line.line.filter(|line| *line > 0) {
            let unit = MaxLen::new(String::new()).expect("an empty text is short");
            values.push(field("line", FieldValueOwned::Integer { value, unit }));
        }
        ScriptItemOwned {
            title: MaxLen::new(title.to_owned()).expect("it is cut to the most"),
            verdict: Verdict::Unchecked,
            values: MaxLen::new(values).expect("there are five at most"),
            bytes: MaxLen::new(Vec::new()).expect("there are none"),
        }
    }
}

/// The value `name` of a line.
fn field(name: &'static str, value: FieldValueOwned) -> ScriptFieldOwned {
    const { assert!(NAME_MAX >= 7, "the names of a line fit") };
    ScriptFieldOwned {
        name: MaxLen::new(name.to_owned()).expect("the names of a line are short"),
        value,
    }
}
