//! The settings of the charts of radio signals, by the names `ve_chart_doc` has for them where it has one.

use crate::spec::Fielded;
use crate::timing::{name_of, named};
use crate::{ChartKind, SpecError};
use serde_json::{Map, Value};
use ve_chart_kinds::radio::{Level, Scheme};

/// The modulations, by their name in a document and for a person.
pub const MODULATIONS: [(Modulation, &str, &str); 7] = [
    (Modulation::Bpsk, "bpsk", "BPSK"),
    (Modulation::Qpsk, "qpsk", "QPSK"),
    (Modulation::Psk8, "8psk", "8-PSK"),
    (Modulation::Qam16, "16qam", "16-QAM"),
    (Modulation::Qam64, "64qam", "64-QAM"),
    (Modulation::Qam256, "256qam", "256-QAM"),
    (Modulation::Qam1024, "1024qam", "1024-QAM"),
];
/// What the levels of a mask can count from without a number.
const REFERENCES: [(MaskReference, &str, &str); 2] = [
    (MaskReference::Absolute, "absolute", "Absolute"),
    (MaskReference::Highest, "highest", "Highest level"),
];
/// How many points a transform may have: the powers of two between these.
pub const POINTS: [u32; 2] = [16, 65_536];
/// Most points of a mask.
pub const MASK_POINTS_MAX: usize = 256;
/// Channels a lane has at most.
const CHANNELS_MAX: u64 = 1_024;

/// A modulation, by the points it can send.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modulation {
    /// 2 points.
    Bpsk,
    /// 4 points on the diagonals.
    Qpsk,
    /// 8 points on a circle.
    Psk8,
    /// 16 points in a square.
    Qam16,
    /// 64 points in a square.
    Qam64,
    /// 256 points in a square.
    Qam256,
    /// 1024 points in a square.
    Qam1024,
}

impl Modulation {
    /// Its points, with a mean power of 1.
    pub(crate) fn scheme(self) -> Option<Scheme> {
        match self {
            Self::Bpsk => Scheme::psk(2),
            Self::Qpsk => Scheme::qam(4),
            Self::Psk8 => Scheme::psk(8),
            Self::Qam16 => Scheme::qam(16),
            Self::Qam64 => Scheme::qam(64),
            Self::Qam256 => Scheme::qam(256),
            Self::Qam1024 => Scheme::qam(1_024),
        }
    }
}

/// What the levels of a mask count from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MaskReference {
    /// The unit of the spectrum.
    Absolute,
    /// The highest level of the spectrum within the mask.
    Highest,
    /// This level.
    Of(f64),
}

impl MaskReference {
    /// As the kind takes it.
    pub(crate) const fn level(self) -> Level {
        match self {
            Self::Absolute => Level::Absolute,
            Self::Highest => Level::Highest,
            Self::Of(level) => Level::Of(level),
        }
    }
}

/// The settings of the charts of radio signals; times in seconds, frequencies in hertz, levels in decibels.
#[derive(Clone, Debug, PartialEq)]
pub struct RadioSettings {
    /// The channel of the lane that is read, from 0: I, where there is a Q.
    pub channel: u32,
    /// The channel that is Q; `None`: the next one for a constellation, none for a spectrum.
    pub quadrature: Option<u32>,
    /// Points of a transform, one of [POINTS]; `None`: the usual ones of the chart.
    pub points: Option<u32>,
    /// Over how many hertz each level of a spectrum is summed; `None`: one step of it.
    pub bandwidth: Option<f64>,
    /// The mask: frequency from [Self::center] and the highest level allowed. Empty for none.
    pub mask: Vec<[f64; 2]>,
    /// Where the frequencies of the mask count from.
    pub center: f64,
    /// Whether the mask is one side only and holds for the other one too.
    pub mirrored: bool,
    /// Where its levels count from.
    pub reference: MaskReference,
    /// The levels with the faintest and the strongest colour of a waterfall; `None`: from the middle one to the highest.
    pub colours: Option<[f64; 2]>,
    /// The points a constellation is held against.
    pub scheme: Modulation,
    /// The time of a symbol; `None`: each sample is one.
    pub symbol: Option<f64>,
    /// The middle of a symbol, in seconds of the session; `None`: where the error is the least.
    pub symbol_start: Option<f64>,
    /// Whether the symbols are brought to the mean power of the scheme.
    pub levelled: bool,
    /// Whether errors are in parts of the outermost point.
    pub of_peak: bool,
}

impl Default for RadioSettings {
    fn default() -> Self {
        Self {
            channel: 0,
            quadrature: None,
            points: None,
            bandwidth: None,
            mask: Vec::new(),
            center: 0.0,
            mirrored: false,
            reference: MaskReference::Absolute,
            colours: None,
            scheme: Modulation::Qpsk,
            symbol: None,
            symbol_start: None,
            levelled: true,
            of_peak: false,
        }
    }
}

impl RadioSettings {
    /// What of them decides what is read of a lane: others need no new read.
    pub(crate) const fn reads(&self) -> (u32, Option<u32>) {
        (self.channel, self.quadrature)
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
        put("channel", (self.channel != usual.channel).then(|| self.channel.into()));
        put("quadrature", self.quadrature.map(Value::from));
        if kind == ChartKind::Constellation {
            let scheme = (self.scheme != usual.scheme).then(|| name_of(&MODULATIONS, self.scheme));
            put("scheme", scheme.flatten().map(Value::from));
            put("symbol", self.symbol.map(Value::from));
            put("symbol_start", self.symbol_start.map(Value::from));
            put("levelled", (self.levelled != usual.levelled).then(|| self.levelled.into()));
            put("of_peak", (self.of_peak != usual.of_peak).then(|| self.of_peak.into()));
            return input;
        }
        put("points", self.points.map(Value::from));
        if kind == ChartKind::Waterfall {
            put("colours", self.colours.map(|colours| colours.to_vec().into()));
            return input;
        }
        put("bandwidth", self.bandwidth.map(Value::from));
        let mask = || self.mask.iter().map(|point| Value::from(point.to_vec())).collect::<Vec<_>>();
        put("mask", (!self.mask.is_empty()).then(|| mask().into()));
        put("center", (self.center != usual.center).then(|| self.center.into()));
        put("mirrored", (self.mirrored != usual.mirrored).then(|| self.mirrored.into()));
        match self.reference {
            MaskReference::Of(level) => put("reference_level", Some(level.into())),
            reference if reference != usual.reference => put("reference", name_of(&REFERENCES, reference).map(Value::from)),
            _ => {}
        }
        input
    }

    /// Those of `kind` in `input`.
    pub(crate) fn read(kind: ChartKind, input: &Fielded<'_>) -> Result<Self, SpecError> {
        let own = Self {
            channel: channel(input, "channel")?.unwrap_or(0),
            quadrature: channel(input, "quadrature")?,
            ..Self::default()
        };
        if own.quadrature == Some(own.channel) {
            return Err(input.wrong("quadrature", "another channel than `channel` belongs here"));
        }
        match kind {
            ChartKind::Constellation => own.of_symbols(input),
            ChartKind::Waterfall => {
                input.only(&["channel", "quadrature", "points", "colours"])?;
                Ok(Self {
                    points: points(input)?,
                    colours: input.rising_pair("colours")?,
                    ..own
                })
            }
            _ => own.of_mask(input),
        }
    }

    fn of_symbols(self, input: &Fielded<'_>) -> Result<Self, SpecError> {
        input.only(&["channel", "quadrature", "scheme", "symbol", "symbol_start", "levelled", "of_peak"])?;
        let symbol = input.length("symbol")?;
        let symbol_start = input.number("symbol_start", &f64::is_finite, "a time in seconds")?;
        if symbol_start.is_some() && symbol.is_none() {
            return Err(input.wrong("symbol_start", "a known clock needs `symbol` too"));
        }
        Ok(Self {
            scheme: named(input, "scheme", &MODULATIONS)?.unwrap_or(self.scheme),
            symbol,
            symbol_start,
            levelled: input.flag("levelled")?.unwrap_or(self.levelled),
            of_peak: input.flag("of_peak")?.unwrap_or(self.of_peak),
            ..self
        })
    }

    fn of_mask(self, input: &Fielded<'_>) -> Result<Self, SpecError> {
        input.only(&[
            "channel",
            "quadrature",
            "points",
            "bandwidth",
            "mask",
            "center",
            "mirrored",
            "reference",
            "reference_level",
        ])?;
        let mirrored = input.flag("mirrored")?.unwrap_or(self.mirrored);
        Ok(Self {
            points: points(input)?,
            bandwidth: input.number("bandwidth", &|b| b > 0.0 && b.is_finite(), "hertz above 0")?,
            mask: mask(input, mirrored)?,
            center: input.number("center", &f64::is_finite, "a frequency in hertz")?.unwrap_or(self.center),
            mirrored,
            reference: reference(input)?.unwrap_or(self.reference),
            ..self
        })
    }
}

/// What the levels of the mask in `input` count from: a name or a level.
fn reference(input: &Fielded<'_>) -> Result<Option<MaskReference>, SpecError> {
    let level = input.number("reference_level", &f64::is_finite, "a level in decibels")?;
    let reference = named(input, "reference", &REFERENCES)?;
    if level.is_some() && reference.is_some() {
        return Err(input.wrong("reference_level", "either `reference` or a level"));
    }
    Ok(level.map(MaskReference::Of).or(reference))
}

fn channel(input: &Fielded<'_>, name: &str) -> Result<Option<u32>, SpecError> {
    let is_channel = |c: f64| c.fract() == 0.0 && (0.0..CHANNELS_MAX as f64).contains(&c);
    Ok(input.number(name, &is_channel, "a channel from 0")?.map(|c| c as u32))
}

fn points(input: &Fielded<'_>) -> Result<Option<u32>, SpecError> {
    let [least, most] = POINTS;
    let is_points = |p: f64| p.fract() == 0.0 && (f64::from(least)..=f64::from(most)).contains(&p) && (p as u32).is_power_of_two();
    let points = input.number("points", &is_points, &format!("a power of two from {least} to {most}"))?;
    Ok(points.map(|p| p as u32))
}

/// The points of the mask in `input`, those of one side where it is `mirrored`.
fn mask(input: &Fielded<'_>, mirrored: bool) -> Result<Vec<[f64; 2]>, SpecError> {
    let Some(list) = input.list("mask")? else { return Ok(Vec::new()) };
    if !(2..=MASK_POINTS_MAX).contains(&list.len()) {
        return Err(input.wrong("mask", &format!("2 to {MASK_POINTS_MAX} points belong here")));
    }
    let pair = |value: &Value| match value.as_array().map(Vec::as_slice) {
        Some([frequency, level]) => Some([frequency.as_f64()?, level.as_f64()?]),
        _ => None,
    };
    let points: Option<Vec<[f64; 2]>> = list.iter().map(pair).collect();
    let points = points.ok_or_else(|| input.wrong("mask", "each point is [frequency in Hz, level]"))?;
    if !is_mask(&points) {
        return Err(input.wrong("mask", "its frequencies belong in rising order; one that is there twice is a step"));
    }
    if mirrored && points.first().is_some_and(|point| point[0] < 0.0) {
        return Err(input.wrong("mask", "a mirrored mask has the frequencies from 0 up"));
    }
    Ok(points)
}

/// Whether the frequencies of `points` go up, a step having one twice.
fn is_mask(points: &[[f64; 2]]) -> bool {
    let is_rising = points.windows(2).all(|pair| pair[0][0] <= pair[1][0]);
    let ends = points.first().zip(points.last());
    is_rising && ends.is_some_and(|(first, last)| first[0] < last[0])
}
