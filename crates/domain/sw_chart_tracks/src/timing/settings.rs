//! The settings of the charts of timing, by the names `ve_chart_doc` has for them where it has one.

use crate::spec::Fielded;
use crate::{ChartKind, SpecError};
use serde_json::{Map, Value, json};
use ve_chart_kinds::timing::{Mask, Quantity};

/// The names of what a chart of edge timing shows, in a document and for a person.
pub const QUANTITIES: [(Quantity, &str, &str); 3] = [
    (Quantity::Error, "error", "How late each edge is"),
    (Quantity::Period, "period", "Length of each period"),
    (Quantity::CycleToCycle, "cycle to cycle", "Change from period to period"),
];
/// The names of the edges a chart takes, in a document and for a person.
pub const EDGES_TAKEN: [(EdgesTaken, &str, &str); 3] = [
    (EdgesTaken::Rising, "rising", "Rising"),
    (EdgesTaken::Falling, "falling", "Falling"),
    (EdgesTaken::Both, "both", "Both"),
];
/// How far past all samples a forbidden stretch goes, as a share of their swing.
const ROOM: f64 = 0.1;
/// Channels a lane has at most.
const CHANNELS_MAX: u64 = 1_024;

/// Which edges of a signal are taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgesTaken {
    /// Those where it rises.
    Rising,
    /// Those where it falls.
    Falling,
    /// All.
    Both,
}

/// The settings of the charts of timing; times in seconds, levels in the unit of the lane.
#[derive(Clone, Debug, PartialEq)]
pub struct TimingSettings {
    /// About the time of a bit; `None`: one edge a period, and for an eye the shortest usual time between two edges.
    pub bit: Option<f64>,
    /// When a bit of an eye begins, in seconds of the session: `bit` is then exact.
    pub bit_start: Option<f64>,
    /// The level between 0 and 1; `None`: midway between the lowest and the highest sample.
    pub threshold: Option<f64>,
    /// How far past the level a signal goes before an edge counts; `None`: a tenth of its swing.
    pub hysteresis: Option<f64>,
    /// Which edges are taken, for an eye those of its clock line; `None`: the rising ones of a clock, all of data.
    pub edges: Option<EdgesTaken>,
    /// What a chart of edge timing shows.
    pub quantity: Quantity,
    /// After more than this many periods without an edge the clock starts anew.
    pub pause: f64,
    /// The share of wrong bits a bathtub's margin is asked for.
    pub target: f64,
    /// Where no trace of an eye may go.
    pub mask: Option<EyeMask>,
    /// The channel of the lane that is read, from 0.
    pub channel: u32,
}

/// The mask of an eye: places in the bit go from 0 to 1, levels are in the unit of the lane.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EyeMask {
    /// A hexagon in the middle.
    pub hexagon: Option<Hexagon>,
    /// The levels forbidden everywhere: under the first and over the second.
    pub limits: Option<[f64; 2]>,
}

/// A hexagon with two tips at half its height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hexagon {
    /// The places of its tips in the bit.
    pub tips: [f64; 2],
    /// Between which places its upper and lower sides are.
    pub flat: [f64; 2],
    /// Its lowest and its highest level.
    pub levels: [f64; 2],
}

impl Default for TimingSettings {
    fn default() -> Self {
        Self {
            bit: None,
            bit_start: None,
            threshold: None,
            hysteresis: None,
            edges: None,
            quantity: Quantity::Error,
            pause: 64.0,
            target: 1e-12,
            mask: None,
            channel: 0,
        }
    }
}

impl TimingSettings {
    /// The edges taken of a source that tells their direction.
    pub(crate) fn taken(&self) -> EdgesTaken {
        let usual = if self.bit.is_some() { EdgesTaken::Both } else { EdgesTaken::Rising };
        self.edges.unwrap_or(usual)
    }

    /// Those by which the edges of an eye's clock line are found.
    pub(crate) fn of_clock(&self) -> Self {
        Self { edges: self.edges, ..Self::default() }
    }

    /// What of them decides what is read of a lane: others need no new read.
    pub(crate) fn reads(&self) -> (EdgesTaken, bool, u32) {
        (self.taken(), self.edges.is_some(), self.channel)
    }

    /// Those of `kind` that are not the usual ones, as `input` has them.
    pub(crate) fn json(&self, kind: ChartKind) -> Map<String, Value> {
        let usual = Self::default();
        let mut input = Map::new();
        let mut put = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                input.insert(name.to_owned(), value);
            }
        };
        put(bit_name(kind), self.bit.map(Value::from));
        put("threshold", self.threshold.map(Value::from));
        put("channel", (self.channel != usual.channel).then(|| self.channel.into()));
        let edges = self.edges.and_then(|edges| name_of(&EDGES_TAKEN, edges));
        put("edges", edges.map(Value::from));
        if kind == ChartKind::Eye {
            put("bit_start", self.bit_start.map(Value::from));
            put("mask", self.mask.map(EyeMask::json));
            return input;
        }
        put("hysteresis", self.hysteresis.map(Value::from));
        put("pause", (self.pause != usual.pause).then(|| self.pause.into()));
        if kind == ChartKind::Bathtub {
            put("target", (self.target != usual.target).then(|| self.target.into()));
        } else {
            let shown = (self.quantity != usual.quantity).then(|| name_of(&QUANTITIES, self.quantity));
            put("show", shown.flatten().map(Value::from));
        }
        input
    }

    /// Those of `kind` in `input`.
    pub(crate) fn read(kind: ChartKind, input: &Fielded<'_>) -> Result<Self, SpecError> {
        let usual = Self::default();
        let is_channel = |c: f64| c.fract() == 0.0 && (0.0..CHANNELS_MAX as f64).contains(&c);
        let channel = input.number("channel", &is_channel, "a channel from 0")?.unwrap_or(0.0) as u32;
        let own = Self {
            bit: input.length(bit_name(kind))?,
            threshold: input.number("threshold", &f64::is_finite, "a level")?,
            edges: named(input, "edges", &EDGES_TAKEN)?,
            channel,
            ..usual
        };
        if kind == ChartKind::Eye {
            own.of_eye(input)
        } else {
            own.of_edges(kind, input)
        }
    }

    /// These with what only an eye has.
    fn of_eye(self, input: &Fielded<'_>) -> Result<Self, SpecError> {
        input.only(&["bit", "bit_start", "threshold", "channel", "mask", "edges"])?;
        let bit_start = input.number("bit_start", &f64::is_finite, "a time in seconds")?;
        if bit_start.is_some() && self.bit.is_none() {
            return Err(input.wrong("bit_start", "a known clock needs `bit` too"));
        }
        Ok(Self { bit_start, mask: mask(input)?, ..self })
    }

    /// These with what the charts of edges have: edge timing and bathtub.
    fn of_edges(self, kind: ChartKind, input: &Fielded<'_>) -> Result<Self, SpecError> {
        let hysteresis = input.number("hysteresis", &|h| h >= 0.0 && h.is_finite(), "a level from 0")?;
        let pause = input.number("pause", &|p| p >= 1.0 && p.is_finite(), "a number of periods from 1")?;
        let own = Self { hysteresis, pause: pause.unwrap_or(self.pause), ..self };
        if kind == ChartKind::Bathtub {
            input.only(&["bit", "threshold", "channel", "hysteresis", "edges", "pause", "target"])?;
            let target = input.number("target", &|t| t > 0.0 && t < 0.5, "a share above 0 and under 0.5")?;
            return Ok(Self { target: target.unwrap_or(own.target), ..own });
        }
        own.of_shown(input)
    }

    /// These with what only edge timing has.
    fn of_shown(self, input: &Fielded<'_>) -> Result<Self, SpecError> {
        input.only(&["period", "threshold", "channel", "hysteresis", "edges", "pause", "show"])?;
        let quantity = named(input, "show", &QUANTITIES)?;
        Ok(Self { quantity: quantity.unwrap_or(self.quantity), ..self })
    }
}

/// What a document calls the time of a bit in a chart of `kind`.
const fn bit_name(kind: ChartKind) -> &'static str {
    match kind {
        ChartKind::EdgeTiming => "period",
        _ => "bit",
    }
}

/// The name of `value` in a document, by the table `names`.
pub(crate) fn name_of<T: Copy + PartialEq>(names: &[(T, &'static str, &str)], value: T) -> Option<&'static str> {
    names.iter().find(|(of, ..)| *of == value).map(|(_, name, _)| *name)
}

/// The value of `names` that field `field` names.
pub(crate) fn named<T: Copy>(input: &Fielded<'_>, field: &str, names: &[(T, &str, &str)]) -> Result<Option<T>, SpecError> {
    let Some(name) = input.text(field)? else { return Ok(None) };
    let found = names.iter().find(|(_, known, _)| *known == name).map(|(value, ..)| *value);
    let known = || names.iter().map(|(_, name, _)| *name).collect::<Vec<_>>().join(", ");
    found
        .map(Some)
        .ok_or_else(|| input.wrong(field, &format!("one of these belongs here: {}", known())))
}

fn mask(input: &Fielded<'_>) -> Result<Option<EyeMask>, SpecError> {
    let Some(value) = input.get("mask") else { return Ok(None) };
    let mask = Fielded::of(value, &input.place("mask"))?;
    mask.only(&["hexagon", "limits"])?;
    let hexagon = mask.get("hexagon").map(|value| hexagon(&Fielded::of(value, &mask.place("hexagon"))?)).transpose()?;
    let limits = mask.rising_pair("limits")?;
    if hexagon.is_none() && limits.is_none() {
        return Err(input.wrong("mask", "one of these belongs here: hexagon, limits"));
    }
    Ok(Some(EyeMask { hexagon, limits }))
}

fn hexagon(value: &Fielded<'_>) -> Result<Hexagon, SpecError> {
    value.only(&["tips", "flat", "levels"])?;
    let pair = |name: &str| value.rising_pair(name)?.ok_or_else(|| value.missing(name));
    let (tips, flat, levels) = (pair("tips")?, pair("flat")?, pair("levels")?);
    let is_in_order = 0.0 <= tips[0] && tips[0] <= flat[0] && flat[1] <= tips[1] && tips[1] <= 1.0;
    if !is_in_order {
        return Err(value.wrong("flat", "between the tips, all of them from 0 to 1"));
    }
    Ok(Hexagon { tips, flat, levels })
}

impl EyeMask {
    fn json(self) -> Value {
        let hexagon = self.hexagon.map(|h| json!({ "tips": h.tips, "flat": h.flat, "levels": h.levels }));
        json!({ "hexagon": hexagon, "limits": self.limits })
    }

    /// The outlines of the mask in an eye whose signal goes from `low` to `high`.
    pub(crate) fn outlines(self, [low, high]: [f64; 2]) -> Mask {
        let mut mask = Mask::new(Vec::new());
        if let Some(h) = self.hexagon {
            mask.parts.extend(Mask::hexagon(h.tips, h.flat, h.levels).parts);
        }
        if let Some([least, most]) = self.limits {
            // a forbidden stretch ends past all samples
            let room = (high - low).max(most - least) * ROOM;
            mask = mask.forbid([least.min(low) - room, least]).forbid([most, most.max(high) + room]);
        }
        mask
    }
}
