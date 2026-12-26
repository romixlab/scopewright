//! What a chart shows, as the JSON document a tile saves and an agent writes.
//!
//! It is a document of `ve_chart_doc`: the same version, names of kinds and settings in `input`. In place of numbers it
//! has `tracks`, which says what of the project is read, and `linked`:
//!
//! ```json
//! {"chart": 1, "kind": "message_ladder", "input": {"limit": 0.005},
//!  "tracks": {"from": [{"run": {"record": "00000000000000000000000000000000", "nonce": 1}, "track": 1}],
//!             "span": [0, 2000000000]},
//!  "linked": true}
//! ```
//!
//! A chart of a network has no `tracks`: its `input` names the file, as `{"touchstone": {"file": "amplifier.s2p"}}`.

use crate::{ChartKind, NetworkSettings, Preset, RadioSettings, SpecError, TimingSettings};
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;
use sw_api_types::{RunId, TrackId, TrackRef};
use sw_capture::{Tick, TickSpan};

/// The version of the document this crate reads and writes.
pub const VERSION: u64 = 1;
/// Longest document, in bytes.
pub const SPEC_JSON_MAX: usize = 64 * 1024;
/// Most tracks a chart reads.
pub const TRACKS_MAX: usize = eventfull_chart_inputs::SOURCES_MAX;
/// Longest title, path or name in it, in bytes.
const TEXT_MAX: usize = 256;
/// Most names in one list of it.
const NAMES_MAX: usize = 64;

/// What a chart shows and what it reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    /// The kind of chart.
    pub kind: ChartKind,
    /// Its title; `None`: the kind's.
    pub title: Option<String>,
    /// The settings of the kind.
    pub settings: Settings,
    /// The tracks it reads, one at least; of an eye the second is its clock line. None for a chart that is of a file.
    pub from: Vec<From>,
    /// What of them, on the session's time; `None`: all.
    pub span: Option<TickSpan>,
    /// Whether it follows the timeline's selection and a click on a mark selects its item.
    pub linked: bool,
}

/// A track a chart reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct From {
    /// The track.
    pub track: TrackRef,
    /// Who sends its items and what they are called.
    pub fields: Fields,
}

/// How the items of a track are read as messages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fields {
    /// By the preset of their type.
    Known,
    /// By this preset, whatever the type.
    Preset(Preset),
    /// By the fields a person or an agent named.
    Named {
        /// The path of the sender.
        sender: String,
        /// The path of the receiver; `None`: all others get it.
        receiver: Option<String>,
        /// The path of the name; `None`: the words of the lane.
        name: Option<String>,
        /// The path of what a question and its answer share.
        id: Option<String>,
        /// The names that ask.
        asks: Vec<String>,
        /// The names that answer.
        answers: Vec<String>,
    },
}

/// The settings of the kinds, those of `ve_chart_doc`; times in seconds.
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// An answer that takes longer is marked.
    pub limit: Option<f64>,
    /// Silences longer than this are folded; `None`: those much longer than usual.
    pub pause: Option<f64>,
    /// Whether every silence is drawn at its length.
    pub keep_pauses: bool,
    /// Which percentiles of the answer times are read.
    pub percentiles: Vec<f64>,
    /// How many of the slowest answers are named.
    pub named: usize,
    /// Over how long each load is taken; `None`: about a hundredth of the time.
    pub window: Option<f64>,
    /// Those of edge timing, eye and bathtub.
    pub timing: TimingSettings,
    /// Those of constellation, spectral mask and waterfall.
    pub radio: RadioSettings,
    /// Those of the charts of a network, and its file.
    pub network: NetworkSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            limit: None,
            pause: None,
            keep_pauses: false,
            percentiles: vec![50.0, 90.0, 99.0],
            named: 5,
            window: None,
            timing: TimingSettings::default(),
            radio: RadioSettings::default(),
            network: NetworkSettings::default(),
        }
    }
}

impl Spec {
    /// A chart of `kind` of all of `track`, linked to the selection.
    pub fn new(kind: ChartKind, track: TrackRef) -> Self {
        Self {
            kind,
            title: None,
            settings: Settings::default(),
            from: vec![From { track, fields: Fields::Known }],
            span: None,
            linked: true,
        }
    }

    /// The chart of `kind`, one that [ChartKind::is_of_file], of the network in the Touchstone file at the path `file`.
    pub fn of_file(kind: ChartKind, file: impl Into<String>) -> Self {
        let network = NetworkSettings { file: file.into(), ..NetworkSettings::default() };
        Self {
            kind,
            title: None,
            settings: Settings { network, ..Settings::default() },
            from: Vec::new(),
            span: None,
            linked: true,
        }
    }

    /// The chart the document `json` describes.
    ///
    /// # Errors
    ///
    /// For a document that is none, of another version or kind, that has a field no one reads, or a value that does not
    /// go: which field, and why.
    pub fn read(json: &str) -> Result<Self, SpecError> {
        let root = parsed(json)?;
        let root = Fielded::of(&root, "")?;
        let kind = kind(&root)?;
        let (from, span) = read_from(kind, &root)?;
        Ok(Self {
            kind,
            title: root.text("title")?,
            settings: settings(kind, root.get("input"))?,
            from,
            span,
            linked: root.flag("linked")?.unwrap_or(true),
        })
    }

    /// The document that [Self::read] reads as this.
    pub fn json(&self) -> Value {
        let mut root = Map::new();
        root.insert("chart".to_owned(), VERSION.into());
        root.insert("kind".to_owned(), self.kind.name().into());
        if let Some(title) = &self.title {
            root.insert("title".to_owned(), title.as_str().into());
        }
        let input = self.settings.json(self.kind);
        if !input.is_empty() {
            root.insert("input".to_owned(), input.into());
        }
        if !self.kind.is_of_file() {
            let span = self.span.map(|span| json!([span.start().0, span.end().0]));
            let from: Vec<Value> = self.from.iter().map(From::json).collect();
            root.insert("tracks".to_owned(), json!({ "from": from, "span": span }));
        }
        root.insert("linked".to_owned(), self.linked.into());
        root.into()
    }

    /// What it is called: its title, else its kind's.
    pub fn title(&self) -> &str {
        self.title.as_deref().unwrap_or(self.kind.title())
    }
}

impl Settings {
    /// Those of `kind` that are not the default, as `input` has them.
    fn json(&self, kind: ChartKind) -> Map<String, Value> {
        let usual = Self::default();
        let mut input = Map::new();
        let mut put = |name: &str, value: Option<Value>| {
            if let Some(value) = value {
                input.insert(name.to_owned(), value);
            }
        };
        match kind {
            ChartKind::MessageLadder => {
                put("limit", self.limit.map(Value::from));
                put("pause", self.pause.map(Value::from));
                put("keep_pauses", self.keep_pauses.then_some(Value::Bool(true)));
            }
            ChartKind::AnswerTimes => {
                put("limit", self.limit.map(Value::from));
                put("percentiles", (self.percentiles != usual.percentiles).then(|| self.percentiles.clone().into()));
                put("named", (self.named != usual.named).then(|| self.named.into()));
            }
            ChartKind::BusLoad => put("window", self.window.map(Value::from)),
            ChartKind::EdgeTiming | ChartKind::Eye | ChartKind::Bathtub => return self.timing.json(kind),
            ChartKind::Constellation | ChartKind::SpectralMask | ChartKind::Waterfall => return self.radio.json(kind),
            ChartKind::SParameters | ChartKind::Smith => return self.network.json(kind),
        }
        input
    }
}

impl From {
    fn json(&self) -> Value {
        let mut from = Map::new();
        from.insert("run".to_owned(), run_json(self.track.run));
        from.insert("track".to_owned(), self.track.track.0.into());
        match &self.fields {
            Fields::Known => {}
            Fields::Preset(preset) => {
                from.insert("as".to_owned(), preset.name().into());
            }
            Fields::Named { sender, receiver, name, id, asks, answers } => {
                let mut fields = Map::new();
                fields.insert("sender".to_owned(), sender.as_str().into());
                for (field, path) in [("receiver", receiver), ("name", name), ("id", id)] {
                    if let Some(path) = path {
                        fields.insert(field.to_owned(), path.as_str().into());
                    }
                }
                for (field, names) in [("asks", asks), ("answers", answers)] {
                    if !names.is_empty() {
                        fields.insert(field.to_owned(), names.clone().into());
                    }
                }
                from.insert("fields".to_owned(), fields.into());
            }
        }
        from.into()
    }
}

/// `run` as the commands write one.
pub(crate) fn run_json(run: RunId) -> Value {
    let record: String = run.record.iter().map(|byte| format!("{byte:02x}")).collect();
    json!({ "record": record, "nonce": run.nonce })
}

/// The JSON value `json` holds.
fn parsed(json: &str) -> Result<Value, SpecError> {
    if json.len() > SPEC_JSON_MAX {
        return Err(SpecError::new("", format!("longer than {SPEC_JSON_MAX} bytes")));
    }
    serde_json::from_str(json).map_err(|error| SpecError::new("", error.to_string()))
}

/// The kind of chart of the document `root`, once its version is one this crate reads.
fn kind(root: &Fielded<'_>) -> Result<ChartKind, SpecError> {
    let version = root.given("chart")?;
    if version.as_f64() != Some(VERSION as f64) {
        return Err(SpecError::new("chart", format!("this app reads version {VERSION}, not {version}")));
    }
    root.only(&["chart", "kind", "title", "input", "tracks", "linked"])?;
    let kind = root.text("kind")?.ok_or_else(|| root.missing("kind"))?;
    ChartKind::named(&kind).ok_or_else(|| {
        let known: Vec<&str> = ChartKind::ALL.iter().map(|kind| kind.name()).collect();
        SpecError::new("kind", format!("no chart of tracks has this name: {}", known.join(", ")))
    })
}

/// The tracks that a chart of `kind` reads by `root`, and the span: none where it is of a file.
fn read_from(kind: ChartKind, root: &Fielded<'_>) -> Result<(Vec<From>, Option<TickSpan>), SpecError> {
    if !kind.is_of_file() {
        return tracks(root.given("tracks")?);
    }
    match root.get("tracks") {
        None => Ok((Vec::new(), None)),
        Some(_) => Err(root.wrong("tracks", "this chart reads the file of input.touchstone, no track")),
    }
}

/// What `tracks` says is read, and which span of it.
fn tracks(tracks: &Value) -> Result<(Vec<From>, Option<TickSpan>), SpecError> {
    let tracks = Fielded::of(tracks, "tracks")?;
    tracks.only(&["from", "span"])?;
    Ok((from(&tracks)?, span(&tracks)?))
}

/// The settings of `kind` in `input`; without it the usual ones.
fn settings(kind: ChartKind, input: Option<&Value>) -> Result<Settings, SpecError> {
    let none = Value::Object(Map::new());
    let input = match input {
        Some(input) => input,
        // a file has no usual one
        None if kind.is_of_file() => &none,
        None => return Ok(Settings::default()),
    };
    let input = &Fielded::of(input, "input")?;
    let usual = Settings::default();
    if kind.is_of_timing() {
        return TimingSettings::read(kind, input).map(|timing| Settings { timing, ..usual });
    }
    if kind.is_of_radio() {
        return RadioSettings::read(kind, input).map(|radio| Settings { radio, ..usual });
    }
    if kind.is_of_file() {
        return NetworkSettings::read(kind, input).map(|network| Settings { network, ..usual });
    }
    match kind {
        ChartKind::MessageLadder => ladder_settings(input),
        ChartKind::AnswerTimes => answer_settings(input),
        _ => load_settings(input),
    }
}

/// The settings of the load of a bus.
fn load_settings(input: &Fielded<'_>) -> Result<Settings, SpecError> {
    input.only(&["window"])?;
    Ok(Settings { window: input.length("window")?, ..Settings::default() })
}

fn ladder_settings(input: &Fielded<'_>) -> Result<Settings, SpecError> {
    input.only(&["limit", "pause", "keep_pauses"])?;
    let pause = input.length("pause")?;
    let keep_pauses = input.flag("keep_pauses")?.unwrap_or(false);
    if keep_pauses && pause.is_some() {
        return Err(input.wrong("pause", "no pause is folded with `keep_pauses`"));
    }
    Ok(Settings {
        limit: input.length("limit")?,
        pause,
        keep_pauses,
        ..Settings::default()
    })
}

fn answer_settings(input: &Fielded<'_>) -> Result<Settings, SpecError> {
    input.only(&["limit", "percentiles", "named"])?;
    let mut settings = Settings { limit: input.length("limit")?, ..Settings::default() };
    if let Some(list) = input.list("percentiles")? {
        let read = list.iter().map(|value| value.as_f64().filter(|p| *p > 0.0 && *p < 100.0));
        let read: Option<Vec<f64>> = read.collect();
        settings.percentiles = read.ok_or_else(|| input.wrong("percentiles", "numbers above 0 and under 100 belong here"))?;
    }
    if let Some(named) = input.get("named") {
        let count = named.as_u64().and_then(|count| usize::try_from(count).ok());
        settings.named = count.ok_or_else(|| input.wrong("named", "a whole number from 0 belongs here"))?;
    }
    Ok(settings)
}

/// One entry of `tracks.from`.
fn one_from(one: &Fielded<'_>) -> Result<From, SpecError> {
    one.only(&["run", "track", "as", "fields"])?;
    let track = one.given("track")?.as_u64();
    let track = TrackId(track.ok_or_else(|| one.wrong("track", "the number of a track belongs here"))?);
    let run = run(one.given("run")?);
    let run = run.ok_or_else(|| one.wrong("run", "a run belongs here: {\"record\": \"32 hex digits\", \"nonce\": 1}"))?;
    Ok(From { track: TrackRef { run, track }, fields: fields(one)? })
}

/// `tracks.from`: one track at least, each once, all of one run.
fn from(tracks: &Fielded<'_>) -> Result<Vec<From>, SpecError> {
    let list = tracks.list("from")?.ok_or_else(|| tracks.missing("from"))?;
    if list.is_empty() || list.len() > TRACKS_MAX {
        return Err(tracks.wrong("from", &format!("1 to {TRACKS_MAX} tracks belong here")));
    }
    let mut seen = BTreeSet::new();
    let mut from = Vec::with_capacity(list.len());
    for (at, value) in list.iter().enumerate() {
        let one = Fielded::of(value, &format!("tracks.from[{at}]"))?;
        let read = one_from(&one)?;
        if !seen.insert(read.track.track) {
            return Err(one.wrong("track", "this track is there twice"));
        }
        from.push(read);
    }
    let runs: BTreeSet<RunId> = from.iter().map(|one| one.track.run).collect();
    if runs.len() > 1 {
        return Err(tracks.wrong("from", "a chart reads tracks of one run"));
    }
    Ok(from)
}

fn run(value: &Value) -> Option<RunId> {
    let digits = value.get("record")?.as_str().filter(|text| text.len() == 32 && text.is_ascii())?;
    let mut record = [0; 16];
    for (byte, at) in record.iter_mut().zip((0..).step_by(2)) {
        *byte = u8::from_str_radix(digits.get(at..at + 2)?, 16).ok()?;
    }
    Some(RunId { record, nonce: value.get("nonce")?.as_u64()? })
}

fn fields(one: &Fielded<'_>) -> Result<Fields, SpecError> {
    let preset = one.text("as")?;
    match (preset, one.get("fields")) {
        (None, None) => Ok(Fields::Known),
        (Some(_), Some(_)) => Err(one.wrong("as", "either a preset or `fields`")),
        (Some(name), None) => Preset::named(&name).map(Fields::Preset).ok_or_else(|| {
            let known: Vec<&str> = Preset::ALL.iter().map(|preset| preset.name()).collect();
            one.wrong("as", &format!("no preset has this name: {}", known.join(", ")))
        }),
        (None, Some(fields)) => named(&Fielded::of(fields, &one.place("fields"))?),
    }
}

/// The fields a person or an agent named.
fn named(fields: &Fielded<'_>) -> Result<Fields, SpecError> {
    fields.only(&["sender", "receiver", "name", "id", "asks", "answers"])?;
    Ok(Fields::Named {
        sender: fields.text("sender")?.ok_or_else(|| fields.missing("sender"))?,
        receiver: fields.text("receiver")?,
        name: fields.text("name")?,
        id: fields.text("id")?,
        asks: fields.names("asks")?,
        answers: fields.names("answers")?,
    })
}

fn span(tracks: &Fielded<'_>) -> Result<Option<TickSpan>, SpecError> {
    let Some(ends) = tracks.list("span")? else { return Ok(None) };
    let ends: Option<Vec<i64>> = ends.iter().map(Value::as_i64).collect();
    let span = match ends.as_deref() {
        Some([from, to]) if from < to => TickSpan::new(Tick(*from), Tick(*to)),
        _ => None,
    };
    let wrong = || tracks.wrong("span", "[from, to] in nanoseconds of the session belongs here, from before to");
    span.map(Some).ok_or_else(wrong)
}

/// An object of the document and where it is.
pub(crate) struct Fielded<'v> {
    object: &'v Map<String, Value>,
    at: String,
}

impl<'v> Fielded<'v> {
    pub(crate) fn of(value: &'v Value, at: &str) -> Result<Self, SpecError> {
        let object = value.as_object().ok_or_else(|| SpecError::new(at, "an object belongs here"))?;
        Ok(Self { object, at: at.to_owned() })
    }

    /// The field `name` with its place in the document.
    pub(crate) fn place(&self, name: &str) -> String {
        if self.at.is_empty() {
            name.to_owned()
        } else {
            format!("{}.{name}", self.at)
        }
    }

    pub(crate) fn wrong(&self, name: &str, why: &str) -> SpecError {
        SpecError::new(self.place(name), why)
    }

    pub(crate) fn missing(&self, name: &str) -> SpecError {
        self.wrong(name, "is missing")
    }

    /// No field but `known`.
    pub(crate) fn only(&self, known: &[&str]) -> Result<(), SpecError> {
        match self.object.keys().find(|name| !known.contains(&name.as_str())) {
            Some(name) => Err(self.wrong(name, &format!("no such field: {}", known.join(", ")))),
            None => Ok(()),
        }
    }

    /// The value of `name`; `None` for one left out or null.
    pub(crate) fn get(&self, name: &str) -> Option<&'v Value> {
        self.object.get(name).filter(|value| !value.is_null())
    }

    pub(crate) fn given(&self, name: &str) -> Result<&'v Value, SpecError> {
        self.get(name).ok_or_else(|| self.missing(name))
    }

    pub(crate) fn text(&self, name: &str) -> Result<Option<String>, SpecError> {
        self.text_upto(name, TEXT_MAX)
    }

    /// A text of at most `length_max` bytes.
    pub(crate) fn text_upto(&self, name: &str, length_max: usize) -> Result<Option<String>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        let text = value.as_str().filter(|text| !text.is_empty() && text.len() <= length_max);
        let text = text.ok_or_else(|| self.wrong(name, &format!("a text of at most {length_max} bytes belongs here")))?;
        Ok(Some(text.to_owned()))
    }

    pub(crate) fn flag(&self, name: &str) -> Result<Option<bool>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        value.as_bool().map(Some).ok_or_else(|| self.wrong(name, "true or false belongs here"))
    }

    /// A length of time in seconds, above 0.
    pub(crate) fn length(&self, name: &str) -> Result<Option<f64>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        let length = value.as_f64().filter(|length| *length > 0.0 && length.is_finite());
        length.map(Some).ok_or_else(|| self.wrong(name, "seconds above 0 belong here"))
    }

    pub(crate) fn list(&self, name: &str) -> Result<Option<&'v [Value]>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        value
            .as_array()
            .map(|list| Some(list.as_slice()))
            .ok_or_else(|| self.wrong(name, "a list belongs here"))
    }

    pub(crate) fn names(&self, name: &str) -> Result<Vec<String>, SpecError> {
        let list = self.list(name)?.unwrap_or_default();
        let names = list.iter().map(|value| value.as_str().filter(|text| text.len() <= TEXT_MAX).map(str::to_owned));
        let names: Option<Vec<String>> = names.collect();
        let names = names.filter(|names| names.len() <= NAMES_MAX);
        names.ok_or_else(|| self.wrong(name, &format!("a list of at most {NAMES_MAX} names belongs here")))
    }

    /// A number that `goes`; `what` it is.
    pub(crate) fn number(&self, name: &str, goes: &dyn Fn(f64) -> bool, what: &str) -> Result<Option<f64>, SpecError> {
        let Some(value) = self.get(name) else { return Ok(None) };
        let number = value.as_f64().filter(|number| goes(*number));
        number.map(Some).ok_or_else(|| self.wrong(name, &format!("{what} belongs here")))
    }

    /// Two numbers, the first under the second.
    pub(crate) fn rising_pair(&self, name: &str) -> Result<Option<[f64; 2]>, SpecError> {
        let Some(list) = self.list(name)? else { return Ok(None) };
        let numbers: Option<Vec<f64>> = list.iter().map(Value::as_f64).collect();
        match numbers.as_deref() {
            Some([low, high]) if low < high => Ok(Some([*low, *high])),
            _ => Err(self.wrong(name, "two numbers belong here, the first under the second")),
        }
    }
}
