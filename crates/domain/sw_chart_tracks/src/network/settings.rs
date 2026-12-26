//! The settings of the charts of a network, by the names `ve_chart_doc` has for them.

use crate::spec::Fielded;
use crate::timing::{name_of, named};
use crate::{ChartKind, SpecError};
use serde_json::{Map, Value, json};
use ve_chart_kinds::radio::twoport::End;
use ve_chart_kinds::radio::{Ask, View};

/// The panes of a chart of S-parameters, by their name in a document and for a person.
pub const VIEWS: [(NetworkView, &str, &str); 4] = [
    (NetworkView::Magnitude, "magnitude", "Magnitude"),
    (NetworkView::Phase, "phase", "Phase"),
    (NetworkView::Delay, "delay", "Group delay"),
    (NetworkView::Smith, "smith", "Smith chart"),
];
/// The ends of a network.
const ENDS: [(NetworkEnd, &str, &str); 2] = [(NetworkEnd::Source, "source", "Source"), (NetworkEnd::Load, "load", "Load")];
/// What a circle with a value is of, by its name in a document.
const CIRCLES: [(Valued, &str, &str); 4] = [
    (Circle::Swr, "swr", "Standing wave ratio"),
    (Circle::Noise, "noise", "Noise figure"),
    (Circle::Gain, "gain", "Gain"),
    (Circle::Matching, "matching", "Matching"),
];
/// The edge of stability in a document.
const STABILITY: &str = "stability";
/// Most parameters, circles or markers of a chart, each.
pub const LISTED_MAX: usize = 64;
/// Longest path of a file, in bytes.
pub const PATH_BYTES_MAX: usize = 4096;

/// Makes a circle of its value.
type Valued = fn(f64) -> Circle;

/// A pane of a chart of S-parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkView {
    /// Decibels.
    Magnitude,
    /// Degrees.
    Phase,
    /// How long a narrow signal takes.
    Delay,
    /// The reflections on a Smith chart; it always comes last.
    Smith,
}

impl NetworkView {
    /// As the kind takes it.
    pub(super) const fn view(self) -> View {
        match self {
            Self::Magnitude => View::Magnitude,
            Self::Phase => View::Phase,
            Self::Delay => View::Delay,
            Self::Smith => View::Smith,
        }
    }
}

/// Which end of a network a Smith chart shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetworkEnd {
    /// The sources at port 1.
    #[default]
    Source,
    /// The loads at port 2.
    Load,
}

impl NetworkEnd {
    /// As the kind takes it.
    pub(super) const fn end(self) -> End {
        match self {
            Self::Source => End::Source,
            Self::Load => End::Load,
        }
    }

    /// Its port, counted from 1.
    pub(super) const fn port(self) -> usize {
        match self {
            Self::Source => 1,
            Self::Load => 2,
        }
    }
}

/// A circle on a Smith chart.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Circle {
    /// All of one standing wave ratio.
    Swr(f64),
    /// The sources of one noise figure, in decibels.
    Noise(f64),
    /// The available gain of a source or the operating gain of a load, in decibels.
    Gain(f64),
    /// What matching this end alone adds to the gain, in decibels.
    Matching(f64),
    /// The edge of stability.
    Stability,
}

impl Circle {
    /// As the kind takes it.
    pub(super) const fn ask(self) -> Ask {
        match self {
            Self::Swr(value) => Ask::Swr(value),
            Self::Noise(value) => Ask::Noise(value),
            Self::Gain(value) => Ask::Gain(value),
            Self::Matching(value) => Ask::Matching(value),
            Self::Stability => Ask::Stability,
        }
    }

    /// Whether it belongs to the network at one frequency, not to every one.
    pub(super) const fn needs_network(self) -> bool {
        !matches!(self, Self::Swr(_))
    }

    /// Its name in a document, and its value.
    const fn told(self) -> (&'static str, Option<f64>) {
        match self {
            Self::Swr(value) => ("swr", Some(value)),
            Self::Noise(value) => ("noise", Some(value)),
            Self::Gain(value) => ("gain", Some(value)),
            Self::Matching(value) => ("matching", Some(value)),
            Self::Stability => (STABILITY, None),
        }
    }

    /// As a document has it.
    pub(super) fn json(self) -> Value {
        let (of, value) = self.told();
        value.map_or_else(|| json!({ "of": of }), |value| json!({ "of": of, "value": value }))
    }

    fn read(value: &Value, at: &str) -> Result<Self, SpecError> {
        let circle = Fielded::of(value, at)?;
        circle.only(&["of", "value"])?;
        let level = circle.number("value", &f64::is_finite, "a number")?;
        if circle.text("of")?.as_deref() == Some(STABILITY) {
            return match level {
                None => Ok(Self::Stability),
                Some(_) => Err(circle.wrong("value", "the edge of stability has no value")),
            };
        }
        let make = named(&circle, "of", &CIRCLES)?.ok_or_else(|| circle.missing("of"))?;
        level.map(make).ok_or_else(|| circle.missing("value"))
    }
}

/// The settings of the charts of a network; frequencies in hertz.
#[derive(Clone, Debug, PartialEq)]
pub struct NetworkSettings {
    /// The path of the Touchstone file.
    pub file: String,
    /// Which S-parameters: the port each goes to and the one it comes from, counted from 1. Empty: the reflection of the
    /// end on a Smith chart, else all of the file, 9 at most.
    pub parameters: Vec<[usize; 2]>,
    /// The frequencies at which every curve is read.
    pub markers: Vec<f64>,
    /// The panes of a chart of S-parameters from the top down.
    pub views: Vec<NetworkView>,
    /// The end that a Smith chart shows.
    pub end: NetworkEnd,
    /// The circles of a Smith chart.
    pub circles: Vec<Circle>,
    /// The frequency the circles are for; `None`: the middle one of the file.
    pub at: Option<f64>,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            file: String::new(),
            parameters: Vec::new(),
            markers: Vec::new(),
            views: vec![NetworkView::Magnitude, NetworkView::Phase],
            end: NetworkEnd::Source,
            circles: Vec::new(),
            at: None,
        }
    }
}

impl NetworkSettings {
    /// Those of `kind` that are not the usual ones, as `input` has them.
    pub(crate) fn json(&self, kind: ChartKind) -> Map<String, Value> {
        let usual = Self::default();
        let mut input = Map::from_iter([("touchstone".to_owned(), json!({ "file": self.file }))]);
        let mut put = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                input.insert(name.to_owned(), value);
            }
        };
        let names = || self.parameters.iter().map(|ports| parameter_name(*ports)).collect::<Vec<_>>();
        put("parameters", (!self.parameters.is_empty()).then(|| names().into()));
        put("markers", (!self.markers.is_empty()).then(|| self.markers.clone().into()));
        if kind == ChartKind::Smith {
            let circles = || self.circles.iter().map(|circle| circle.json()).collect::<Vec<_>>();
            put("end", (self.end != usual.end).then(|| name_of(&ENDS, self.end)).flatten().map(Value::from));
            put("circles", (!self.circles.is_empty()).then(|| circles().into()));
            put("at", self.at.map(Value::from));
        } else {
            let views = || self.views.iter().filter_map(|view| name_of(&VIEWS, *view)).collect::<Vec<_>>();
            put("views", (self.views != usual.views).then(|| views().into()));
        }
        input
    }

    /// Those of `kind` in `input`.
    pub(crate) fn read(kind: ChartKind, input: &Fielded<'_>) -> Result<Self, SpecError> {
        let file = Fielded::of(input.given("touchstone")?, &input.place("touchstone"))?;
        file.only(&["file"])?;
        let own = Self {
            file: file.text_upto("file", PATH_BYTES_MAX)?.ok_or_else(|| file.missing("file"))?,
            parameters: each(input, "parameters", "names such as S21", |value| parameter(value.as_str()?))?.unwrap_or_default(),
            markers: each(input, "markers", "frequencies in hertz from 0", frequency)?.unwrap_or_default(),
            ..Self::default()
        };
        if kind == ChartKind::Smith {
            own.of_smith(input)
        } else {
            own.of_sweep(input)
        }
    }

    /// These with what only a Smith chart has.
    fn of_smith(self, input: &Fielded<'_>) -> Result<Self, SpecError> {
        input.only(&["touchstone", "parameters", "markers", "end", "circles", "at"])?;
        let circles = listed(input, "circles")?.unwrap_or_default().iter().enumerate();
        let circles = circles.map(|(n, value)| Circle::read(value, &format!("{}[{n}]", input.place("circles"))));
        Ok(Self {
            end: named(input, "end", &ENDS)?.unwrap_or_default(),
            circles: circles.collect::<Result<_, _>>()?,
            at: input.number("at", &|at| at >= 0.0 && at.is_finite(), "a frequency in hertz from 0")?,
            ..self
        })
    }

    /// These with what only a chart over frequency has.
    fn of_sweep(self, input: &Fielded<'_>) -> Result<Self, SpecError> {
        input.only(&["touchstone", "parameters", "markers", "views"])?;
        let view = |value: &Value| {
            let name = value.as_str()?;
            VIEWS.iter().find(|(_, known, _)| *known == name).map(|(view, ..)| *view)
        };
        let views = each(input, "views", "magnitude, phase, delay or smith", view)?.unwrap_or_else(|| self.views.clone());
        let is_twice = views.iter().enumerate().any(|(n, view)| views.iter().skip(n + 1).any(|other| other == view));
        if views.is_empty() || is_twice {
            return Err(input.wrong("views", "one to four panes belong here, each once"));
        }
        Ok(Self { views, ..self })
    }
}

/// The list `name`, at most [LISTED_MAX] long.
fn listed<'v>(input: &Fielded<'v>, name: &str) -> Result<Option<&'v [Value]>, SpecError> {
    let list = input.list(name)?;
    if list.is_some_and(|list| list.len() > LISTED_MAX) {
        return Err(input.wrong(name, &format!("at most {LISTED_MAX} belong here")));
    }
    Ok(list)
}

/// Each entry of the list `name` as `read` takes it; `what` belongs there.
fn each<T>(input: &Fielded<'_>, name: &str, what: &str, read: impl Fn(&Value) -> Option<T>) -> Result<Option<Vec<T>>, SpecError> {
    let Some(list) = listed(input, name)? else { return Ok(None) };
    let read: Option<Vec<T>> = list.iter().map(read).collect();
    read.map(Some).ok_or_else(|| input.wrong(name, &format!("a list of {what} belongs here")))
}

fn frequency(value: &Value) -> Option<f64> {
    value.as_f64().filter(|at| *at >= 0.0 && at.is_finite())
}

/// `S21` of what goes to port 2 from port 1; `S10,2` where a port has two digits.
pub(super) fn parameter_name([to, from]: [usize; 2]) -> String {
    let comma = if to > 9 || from > 9 { "," } else { "" };
    format!("S{to}{comma}{from}")
}

/// The ports that `text` names: `S21` is to 2, from 1.
fn parameter(text: &str) -> Option<[usize; 2]> {
    let digits = text.strip_prefix(['S', 's'])?;
    let (to, from) = match digits.split_once(',') {
        Some(pair) => pair,
        None if digits.len() == 2 && digits.is_ascii() => digits.split_at(1),
        None => return None,
    };
    let ports = [to.parse().ok()?, from.parse().ok()?];
    ports.iter().all(|port| *port > 0).then_some(ports)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_parameter_is_named_by_its_ports() {
        for (name, ports) in [("S21", [2, 1]), ("S10,2", [10, 2]), ("S1,12", [1, 12])] {
            assert_eq!((parameter(name), parameter_name(ports).as_str()), (Some(ports), name));
        }
        for wrong in ["S2", "S01", "21", "S123", "S1,", "S\u{e9}"] {
            assert_eq!(parameter(wrong), None, "{wrong}");
        }
    }
}
