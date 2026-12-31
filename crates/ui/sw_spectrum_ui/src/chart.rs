//! The chart of the Spectrum view: the lines of the level, the average, the highest and the kept trace, the noise floor,
//! the limits, the names of the tones and the cursors.

use super::compute::{Lines, Shown};
use super::look::{Limit, Look};
use super::readout::{tone_name, words_of_excess};
use sw_sound::channel_name;
use ve_chart::{Axis, Chart, Dash, DecibelOf, Layer, Mark, Name, Pane, Role, Rule, Scale, Series, Span, Xy};

/// The names of the cursors.
pub(super) const CURSORS: [&str; 2] = ["A", "B"];
/// The width of the line of a level, in points: millions of bins stay fine.
const THIN: f32 = 1.0;

/// The chart, and which of its layers are the level now.
#[derive(Clone, Debug)]
pub(super) struct Drawn {
    pub(super) chart: Chart,
    /// The layer of the first channel's level; the others follow.
    pub(super) level: usize,
}

/// The colour of a channel: past 255 of them they repeat.
fn series(channel: usize) -> ve_chart::Look {
    ve_chart::Look::series(u8::try_from(channel % 256).unwrap_or_default())
}

/// `what`, of a channel's `name` where the series has several.
fn of_channel(what: &str, name: &str) -> String {
    if name.is_empty() {
        what.to_owned()
    } else {
        format!("{what}, {name}")
    }
}

impl Drawn {
    /// The chart of `shown` as `look` draws it; `kept` names the trace compared with. `None` where nothing is shown, or on
    /// axes no chart has.
    pub(super) fn of(shown: &Shown, look: &Look, kept: Option<&str>) -> Option<Self> {
        let lines = shown.lines.as_ref()?;
        let count = lines.level.len();
        let names: Vec<String> = (0..count)
            .map(|channel| {
                if count > 1 {
                    channel_name(channel, (count, shown.sound))
                } else {
                    String::new()
                }
            })
            .collect();
        let name = |channel: usize| names.get(channel).map_or("", String::as_str);
        let mut layers = limits(&look.limits, lines);
        let kept_name = kept.unwrap_or_default();
        layers.extend(lines.kept.iter().enumerate().map(|(channel, line)| {
            let dashed = ve_chart::Look::role(Role::Quiet).dash(Dash::Dashed).width(THIN);
            Layer::new(of_channel(kept_name, name(channel)), Mark::Line(line.clone()), dashed)
        }));
        layers.extend(lines.highest.iter().enumerate().map(|(channel, line)| {
            Layer::new(
                of_channel("Highest", name(channel)),
                Mark::Line(line.clone()),
                series(channel).dash(Dash::Dotted).width(THIN),
            )
        }));
        layers.extend(lines.floor.iter().map(|line| {
            let dashed = ve_chart::Look::role(Role::Outline).dash(Dash::Dashed).width(THIN);
            Layer::new("Noise floor", Mark::Line(line.clone()), dashed)
        }));
        let level = layers.len();
        layers.extend(lines.level.iter().enumerate().map(|(channel, line)| {
            // the average is read then, and the newest stands back
            let is_back = !lines.average.is_empty();
            let look = if is_back {
                ve_chart::Look::role(Role::Quiet)
            } else {
                series(channel)
            };
            let thin = look.width(THIN);
            match name(channel) {
                name if is_back => Layer::new(of_channel("Newest", name), Mark::Line(line.clone()), thin),
                "" => Layer::new("Level", Mark::Line(line.clone()), thin.unnamed()),
                name => Layer::new(name, Mark::Line(line.clone()), thin),
            }
        }));
        layers.extend(lines.average.iter().enumerate().map(|(channel, line)| {
            Layer::new(of_channel("Average", name(channel)), Mark::Line(line.clone()), series(channel).width(THIN * 2.0))
        }));
        if !look.no_peaks {
            layers.extend(tones(lines, look.channel));
        }
        layers.extend(look.cursors.iter().zip(CURSORS).filter_map(|(at, name)| {
            let rule = Mark::Rule(Rule::X((*at)?));
            Some(Layer::new(name, rule, ve_chart::Look::role(Role::Outline)).over())
        }));
        let plane = Xy::new(across(lines, look.log_frequency)?, up(lines)?);
        Some(Self { chart: Chart::new([Pane::new(plane, layers)]), level })
    }
}

/// The axis of frequency.
fn across(lines: &Lines, log: bool) -> Option<Axis> {
    let [low, high] = lines.across;
    let axis = Axis::new("Frequency", "Hz");
    Some(if log {
        axis.scale(Scale::Log).over(Span::new(lines.least, high)?)
    } else {
        axis.over(Span::new(low, high)?)
    })
}

/// The axis of level.
fn up(lines: &Lines) -> Option<Axis> {
    let axis = Axis::new("Level", lines.reference.unit()).scale(Scale::Decibel(DecibelOf::Level));
    Some(axis.over(Span::new(lines.up[0], lines.up[1])?))
}

/// The limits, those passed as faults which say by how much.
fn limits(limits: &[Limit], lines: &Lines) -> Vec<Layer> {
    let layer = |(nth, limit): (usize, &Limit)| {
        let line = Series::new(limit.between.to_vec(), vec![limit.level; 2]).ok()?;
        let passed = lines.passed.iter().find(|excess| excess.limit == nth);
        let (role, name) = match passed {
            Some(excess) => (Role::Fault, words_of_excess(excess)),
            None => (Role::Outline, "Limit".to_owned()),
        };
        Some(Layer::new(name, Mark::Line(line), ve_chart::Look::role(role).dash(Dash::DashDot)).over())
    };
    limits.iter().enumerate().filter_map(layer).collect()
}

/// The names of the tones, each at its top.
fn tones(lines: &Lines, channel: usize) -> Option<Layer> {
    let line = lines.average.get(channel).or_else(|| lines.level.get(channel))?;
    let tones = lines.tones.tones.iter().filter(|tone| tone.bin < line.len());
    let names: Vec<Name> = tones.map(|tone| Name::new(line.point(tone.bin), tone_name(tone))).collect();
    (!names.is_empty()).then(|| Layer::new("Tones", Mark::Names(names), ve_chart::Look::role(Role::Outline)).over())
}
