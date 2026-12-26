//! The settings of edge timing, eye and bathtub.

use crate::tip;
use crate::tools::{DRAG, Lanes, MICRO, time};
use sw_chart_tracks::{ChartKind, EDGES_TAKEN, EyeMask, Fields, Figure, From, Hexagon, QUANTITIES, Spec, TimingSettings};
use ve_theme::Tip;

/// The time of a bit when it is switched on and no chart tells one, in seconds.
const BIT: f64 = 1e-6;
/// The smallest step of a level by a point of a drag.
const LEVEL_STEP: f64 = 1e-3;
/// How far a place in the bit moves by a point of a drag.
const PLACE_STEP: f64 = 0.002;
/// The decades of the share of wrong bits that a margin can be asked for.
const DECADES: core::ops::RangeInclusive<i32> = 2..=30;
/// Most periods without an edge before the clock starts anew.
const PAUSES: core::ops::RangeInclusive<f64> = 1.0..=1e6;
/// The most channels of a lane.
pub(crate) const CHANNELS_MAX: u32 = 1_024;
/// The tips and the sides of a new mask, in the bit.
const HEXAGON: [[f64; 2]; 2] = [[0.25, 0.75], [0.4, 0.6]];
/// Its lower and upper side, from the level of 0 to that of 1.
const SIDES: [f64; 2] = [0.3, 0.7];
/// The levels no trace may pass when they are switched on, on the same scale.
const LIMITS: [f64; 2] = [-0.3, 1.3];

/// The settings of the chart of timing `wanted`; `figure` is the one shown now.
pub(crate) fn ui(ui: &mut egui::Ui, wanted: &mut Spec, (figure, lanes): (Option<&Figure>, &Lanes<'_>)) {
    let kind = wanted.kind;
    if kind == ChartKind::Eye {
        clock_line(ui, wanted, lanes);
    }
    let has_line = wanted.from.len() > 1;
    let settings = &mut wanted.settings.timing;
    if kind != ChartKind::Eye || !has_line {
        bit(ui, (kind, settings), figure);
    }
    if kind != ChartKind::Eye || has_line {
        edges(ui, settings);
    }
    if kind == ChartKind::EdgeTiming {
        quantities(ui, settings);
    }
    let about = "Only for samples: the level an edge crosses, in the unit of the lane. Off: midway between low and high.";
    let middle = figure.and_then(|figure| figure.read["threshold"].as_f64()).unwrap_or_default();
    level(ui, ("Level", about), (&mut settings.threshold, middle));
    if kind == ChartKind::Eye {
        mask(ui, (&mut settings.mask, figure));
        channel(ui, &mut settings.channel);
        return;
    }
    let about = "Only for samples: how far past the level the signal goes before an edge counts, so that noise makes none. Off: a tenth \
                 of its swing.";
    level(ui, ("Hysteresis", about), (&mut settings.hysteresis, 0.0));
    settings.hysteresis = settings.hysteresis.map(|past| past.max(0.0));
    ui.horizontal(|ui| {
        let about = "After more periods than this without an edge the even clock starts anew, with a phase of its own.";
        let field = egui::DragValue::new(&mut settings.pause).range(PAUSES).max_decimals(0).suffix(" periods");
        let _name = ui.label("Pause after");
        let _shown = tip("Pause after", about, ui.add(field));
    });
    if kind == ChartKind::Bathtub {
        target(ui, settings);
    }
    channel(ui, &mut settings.channel);
}

/// What edge timing shows of each edge.
fn quantities(ui: &mut egui::Ui, settings: &mut TimingSettings) {
    ui.horizontal(|ui| {
        for (quantity, _, name) in QUANTITIES {
            let about = "What the chart shows of each edge or period. The values of all three are read in any case.";
            if tip(name, about, ui.add(egui::Button::selectable(settings.quantity == quantity, name))).clicked() {
                settings.quantity = quantity;
            }
        }
    });
}

/// Which lane is the clock line of an eye: none, or one of the same recording.
fn clock_line(ui: &mut egui::Ui, wanted: &mut Spec, lanes: &Lanes<'_>) {
    let clocks = (lanes.clocks)();
    let line = wanted.from.get(1).map(|from| from.track);
    let name = |track| clocks.iter().find(|(clock, _)| *clock == track).map(|(_, name)| name.clone());
    let shown = line.map_or_else(|| "none".to_owned(), |track| name(track).unwrap_or_else(|| "a lane that is gone".to_owned()));
    let mut chosen = line;
    ui.horizontal(|ui| {
        let _name = ui.label("Clock line");
        let list = egui::ComboBox::from_id_salt("chart.clock_line").selected_text(shown);
        let list = list.show_ui(ui, |ui| {
            let _none = ui.selectable_value(&mut chosen, None, "none");
            for (clock, name) in &clocks {
                let _lane = ui.selectable_value(&mut chosen, Some(*clock), name);
            }
        });
        let about = "The lane whose edges sample the bits, each in its middle. None: the clock comes from the signal's own edges. Only \
                     lanes of this recording and on its clock can be one.";
        let off = clocks.is_empty().then_some("This recording has no other lane with edges on the same clock.");
        let _shown = Tip::new("Clock line").text(about).off_because(off).show(list.response);
    });
    if chosen != line {
        wanted.from.truncate(1);
        wanted.from.extend(chosen.map(|track| From { track, fields: Fields::Known }));
    }
}

/// About how long a bit takes.
fn bit(ui: &mut egui::Ui, (kind, settings): (ChartKind, &mut TimingSettings), figure: Option<&Figure>) {
    let about = match kind {
        ChartKind::Eye => {
            "About the time of one bit, within a few percent: the exact one is found from the edges. Off: the shortest usual time \
             between two edges."
        }
        _ => {
            "For data: about the time of one bit, so that an edge may be missing where two bits are equal. Off: a clock, with one edge \
             a period."
        }
    };
    let field = if kind == ChartKind::EdgeTiming { "period_s" } else { "bit_s" };
    let found = figure.and_then(|figure| figure.read[field]["value"].as_f64()).unwrap_or(BIT);
    let before = settings.bit;
    time(ui, ("Bit time", about), (&mut settings.bit, found), MICRO);
    if settings.bit != before {
        // a clock given exactly was of the old time
        settings.bit_start = None;
    }
}

/// Which edges are taken.
fn edges(ui: &mut egui::Ui, settings: &mut TimingSettings) {
    ui.horizontal(|ui| {
        let _name = ui.label("Edges");
        let about = "Which edges are taken. Of a clock take those of one direction: its duty cycle is then no jitter.";
        let usual = "The rising ones of a clock, and both of data, for which a bit time is set.";
        if tip("Usual", usual, ui.add(egui::Button::selectable(settings.edges.is_none(), "Usual"))).clicked() {
            settings.edges = None;
        }
        for (edges, _, name) in EDGES_TAKEN {
            let button = egui::Button::selectable(settings.edges == Some(edges), name);
            if tip(name, about, ui.add(button)).clicked() {
                settings.edges = Some(edges);
            }
        }
    });
}

/// The share of wrong bits that a margin is asked for, by its decade.
fn target(ui: &mut egui::Ui, settings: &mut TimingSettings) {
    ui.horizontal(|ui| {
        let about = "How much of the bit is left open is told for this share of wrong bits: one in 10 to this power.";
        let _name = ui.label("Wrong bits: 1 in 10 to the");
        let mut decade = -(settings.target.log10().round() as i32);
        let field = egui::DragValue::new(&mut decade).range(DECADES);
        if tip("Wrong bits", about, ui.add(field)).changed() {
            settings.target = format!("1e-{decade}").parse().unwrap_or(settings.target);
        }
    });
}

/// The channel that is read, counted from 1 as the menus of lanes do.
pub(crate) fn channel(ui: &mut egui::Ui, channel: &mut u32) {
    ui.horizontal(|ui| {
        let about = "Only for samples: which channel of the lane is read. A mono lane has channel 1 alone.";
        let _name = ui.label("Channel");
        let mut number = channel.saturating_add(1);
        if tip("Channel", about, ui.add(egui::DragValue::new(&mut number).range(1..=CHANNELS_MAX))).changed() {
            *channel = number.saturating_sub(1);
        }
    });
}

/// A level that may be unset, in the unit of the lane; `usual` when it is switched on.
fn level(ui: &mut egui::Ui, (name, about): (&str, &str), (value, usual): (&mut Option<f64>, f64)) {
    ui.horizontal(|ui| {
        let mut is_set = value.is_some();
        if tip(name, about, ui.checkbox(&mut is_set, name)).changed() {
            *value = is_set.then_some(usual);
        }
        let mut at = value.unwrap_or(usual);
        let off = (!is_set).then_some("Switch it on to set the level.");
        let speed = step(at);
        let field = egui::DragValue::new(&mut at).speed(speed);
        if Tip::new(name).text(about).off_because(off).show(ui.add_enabled(is_set, field)).changed() {
            *value = Some(at);
        }
    });
}

/// How much `level` changes by a point of a drag.
fn step(level: f64) -> f64 {
    (level.abs() * DRAG).max(LEVEL_STEP)
}

/// The mask of an eye: a hexagon in its middle, and levels that no trace may pass.
fn mask(ui: &mut egui::Ui, (mask, figure): (&mut Option<EyeMask>, Option<&Figure>)) {
    let level = |n: usize| figure.and_then(|figure| figure.read["levels"][n]["mean"]["value"].as_f64());
    let (low, high) = level(0).zip(level(1)).unwrap_or((0.0, 1.0));
    let between = |shares: [f64; 2]| shares.map(|share| low + share * (high - low));
    let mut wanted = mask.unwrap_or_default();
    let about = "A hexagon that no trace may touch. A click on a hit selects its bit on the timeline.";
    let mut has_hexagon = wanted.hexagon.is_some();
    if tip("Mask", about, ui.checkbox(&mut has_hexagon, "Mask in the middle")).changed() {
        let [tips, flat] = HEXAGON;
        wanted.hexagon = has_hexagon.then(|| Hexagon { tips, flat, levels: between(SIDES) });
    }
    if let Some(hexagon) = &mut wanted.hexagon {
        let about = "Where in the bit, from 0 at its start to 1 at its end.";
        let [left, right] = hexagon.tips;
        pair(ui, ("Tips", about), (&mut hexagon.tips, PLACE_STEP), [0.0, 1.0]);
        pair(ui, ("Flat sides", about), (&mut hexagon.flat, PLACE_STEP), [left, right]);
        // the flat sides stay between the tips
        let [from, to] = hexagon.flat;
        hexagon.tips = [hexagon.tips[0].min(from), hexagon.tips[1].max(to)];
        let about = "The lower and the upper side, in the unit of the lane.";
        let speed = step(hexagon.levels[1] - hexagon.levels[0]);
        pair(ui, ("Levels", about), (&mut hexagon.levels, speed), [f64::MIN, f64::MAX]);
    }
    let about = "No trace may go under the first level or over the second, anywhere in the bit.";
    let mut has_limits = wanted.limits.is_some();
    if tip("Limits", about, ui.checkbox(&mut has_limits, "Limits of the level")).changed() {
        wanted.limits = has_limits.then(|| between(LIMITS));
    }
    if let Some(limits) = &mut wanted.limits {
        let speed = step(limits[1] - limits[0]);
        pair(ui, ("Limits", about), (limits, speed), [f64::MIN, f64::MAX]);
    }
    *mask = Some(wanted).filter(|mask| *mask != EyeMask::default());
}

/// Two numbers from `least` to `most`, the first under the second; a change that breaks the order is not taken.
pub(crate) fn pair(ui: &mut egui::Ui, (name, about): (&str, &str), (value, speed): (&mut [f64; 2], f64), [least, most]: [f64; 2]) {
    let mut wanted = *value;
    ui.horizontal(|ui| {
        let _name = ui.label(name);
        for end in &mut wanted {
            let field = egui::DragValue::new(end).range(least..=most).speed(speed);
            let _shown = tip(name, about, ui.add(field));
        }
    });
    if wanted[0] < wanted[1] {
        *value = wanted;
    }
}
