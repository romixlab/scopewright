//! The level of an input, a bar per channel on the input's scale, each with the tick that records the channel (REC-2).

mod scale;

use self::scale::Scale;
use crate::drawn::Drawn;
use crate::model::{Ask, Key};
use crate::verdict::{Channel, Heard, db, hold, is_off};
use egui::{Align, Align2, FontId, Layout, Rect, Response, Sense, Stroke, Ui, WidgetInfo, WidgetType, pos2, vec2};
use sw_api::sw_session_api::{ChannelReadingOwned, InputScaleOwned, SourceInfoOwned, SourceTakesOwned, TAKE_CHANNELS_OFF_MAX};
use sw_settings::RecordSettings;
use ve_theme::props::Checkbox;
use ve_theme::{Tip, Tokens, Tone, UiExt as _, number_font};
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// The numbers under a large level, in decibels.
// spirit-level: allow(exact-units-plain-number) places on a drawn scale
const AXIS_DB: [f64; 6] = [-90.0, -60.0, -40.0, -24.0, -6.0, 0.0];

/// Above this level a clipped sound shows as clipped; under it the clipping is over.
// spirit-level: allow(exact-units-plain-number) a place on a drawn scale
const CLIPS_DB: f64 = -1.0;

/// How much of the scale a peak falls in a second: 24 dB of a sound's.
// spirit-level: allow(exact-units-plain-number) a share of the drawn scale
const FALL: f32 = 24.0 / 90.0;

/// How long an average takes for 63 % of the way to the next one, in seconds.
// spirit-level: allow(exact-units-plain-number) egui's clock counts plain seconds
const GLIDE_S: f32 = 0.08;

/// A bar this near its level stands still.
// spirit-level: allow(exact-units-plain-number) a share of the drawn scale
const REST: f32 = 0.000_5;

/// How long a number stands before it is drawn again, in seconds: 4 times a second.
// spirit-level: allow(exact-units-plain-number) egui's clock counts plain seconds
const NUMBER_S: f64 = 0.25;

/// What stands in place of a number while nothing is heard: no level is no zero.
const NOTHING: &str = "–";

/// The number of a sound whose every sample is zero.
const SILENCE: &str = "−∞";

/// How large a level is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Size {
    /// In a row of the list.
    Row,
    /// Beside the list, with the scale's numbers (REC-8).
    Large,
}

impl Size {
    /// The height of a bar, in points.
    fn bar(self) -> f32 {
        match self {
            Self::Row => 10.0,
            Self::Large => 26.0,
        }
    }

    /// The width a channel's name and tick take, in points.
    fn name(self) -> f32 {
        match self {
            Self::Row => 92.0,
            Self::Large => 116.0,
        }
    }

    fn number(self, t: &Tokens) -> f32 {
        match self {
            Self::Row => t.type_scale.monospace.size,
            Self::Large => t.type_scale.heading.size,
        }
    }
}

/// The bars of an input between two frames.
#[derive(Debug, Default)]
pub(crate) struct Bars {
    bars: Vec<Bar>,
    /// The egui time they moved last.
    // spirit-level: allow(exact-units-plain-number) egui's clock counts plain seconds
    moved: Option<f64>,
    /// The highest value seen of a scale without ends.
    // spirit-level: allow(exact-units-plain-number) the unit is the input's, known only when it runs
    seen: f64,
}

/// One bar, as shares of its scale.
#[derive(Debug, Default)]
struct Bar {
    /// `None` while nothing is heard.
    level: Option<Level>,
    /// The number, and the egui time it was written.
    // spirit-level: allow(exact-units-plain-number) egui's clock counts plain seconds
    number: Option<(f64, String)>,
}

/// Where a channel stands on its scale: shares of it, 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Level {
    peak: f32,
    average: f32,
    held: Option<f32>,
}

impl Level {
    /// The level `passed` seconds after `self`, on its way to `to`: a peak shows at once and falls slowly, an average
    /// glides.
    // spirit-level: allow(exact-units-plain-number) egui's clock counts plain seconds
    fn toward(self, to: Self, passed: f32) -> Self {
        let left = (to.average - self.average) * (-passed / GLIDE_S).exp();
        Self {
            peak: to.peak.max(self.peak - FALL * passed),
            average: if left.abs() < REST { to.average } else { to.average - left },
            held: to.held,
        }
    }
}

/// One channel as this frame shows it.
#[derive(Debug, Clone, PartialEq)]
struct Look {
    level: Option<Level>,
    number: String,
    tone: Tone,
}

/// What a channel stands at now: its level, the number to write and the bar's tone.
fn now(heard: &Heard, channel: &Channel, given: &ChannelReadingOwned, scale: &Scale, input: Told<'_>) -> Look {
    let nothing = Look { level: None, number: NOTHING.to_owned(), tone: Tone::Good };
    let held = heard.highest(channel, hold(input.settings));
    let beyond = channel.beyond(input.scale).get() > 0;
    match given {
        ChannelReadingOwned::Level { peak, average, .. } => {
            let share = |level: Option<f64>| level.map_or(0.0, |level| scale.share(level));
            let tone = match held {
                Some(held) if beyond && held > CLIPS_DB => Tone::Crit,
                Some(held) if held > db(input.settings.level_zone().1) => Tone::Warn,
                _ => Tone::Good,
            };
            Look {
                level: Some(Level {
                    peak: share(peak.map(db)),
                    average: share(average.map(db)),
                    held: held.map(|held| scale.share(held)),
                }),
                number: held.map_or_else(|| SILENCE.to_owned(), |held| scale.number(held)),
                tone,
            }
        }
        ChannelReadingOwned::Value { highest, average, .. } => Look {
            level: Some(Level {
                peak: scale.share(highest.to_f64()),
                average: scale.share(average.to_f64()),
                held: held.map(|held| scale.share(held)),
            }),
            number: scale.number(average.to_f64()),
            tone: if beyond { Tone::Crit } else { Tone::Good },
        },
        ChannelReadingOwned::Items { .. } => channel.rate().map_or(nothing, |rate| {
            let share = scale.share(rate);
            Look {
                level: Some(Level { peak: share, average: share, held: None }),
                number: scale.number(rate),
                tone: Tone::Good,
            }
        }),
        ChannelReadingOwned::Unknown(_) => nothing,
    }
}

/// What the input tells of its level, and how the person wants it judged.
#[derive(Debug, Clone, Copy)]
struct Told<'a> {
    scale: Option<&'a InputScaleOwned>,
    settings: &'a RecordSettings,
}

impl Bars {
    /// Grows a scale without ends to what `heard` brought.
    fn see(&mut self, channel: &Channel, given: &ChannelReadingOwned) {
        let value = match given {
            ChannelReadingOwned::Value { highest, .. } => highest.to_f64(),
            ChannelReadingOwned::Items { .. } => channel.rate().unwrap_or(0.0),
            ChannelReadingOwned::Level { .. } | ChannelReadingOwned::Unknown(_) => 0.0,
        };
        self.seen = self.seen.max(value);
    }

    /// Moves the bars toward `looks` at the egui time `now`, and writes the numbers that are due; whether a bar still
    /// moves.
    // spirit-level: allow(exact-units-plain-number) egui's clock counts plain seconds
    fn advance(&mut self, looks: &mut [Look], now: f64) -> bool {
        let passed = (now - self.moved.unwrap_or(now)).max(0.0) as f32;
        self.moved = Some(now);
        self.bars.resize_with(looks.len(), Bar::default);
        let mut is_moving = false;
        for (bar, look) in self.bars.iter_mut().zip(looks) {
            let was_heard = bar.level.is_some();
            let level = look.level.map(|to| bar.level.map_or(to, |from| from.toward(to, passed)));
            is_moving |= level != look.level;
            bar.level = level;
            look.level = level;
            match &bar.number {
                Some((at, text)) if was_heard == level.is_some() && now - at < NUMBER_S => look.number.clone_from(text),
                _ => bar.number = Some((now, look.number.clone())),
            }
        }
        is_moving
    }
}

/// Draws the level of `source` in `size` from what was heard of it; a tick asks to lay out its channels.
pub(crate) fn meter(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned, size: Size) -> Option<Ask> {
    let off = drawn.off(source);
    let settings = drawn.settings;
    let scale = drawn.shown.input(&source.source).map(|input| &input.scale);
    let told = Told { scale, settings: &settings };
    let (scale, looks) = match drawn.view.heard.get_mut(&Key::of(&source.source)) {
        Some(heard) => looks(ui, heard, told, channels(source)),
        None => (Scale::of(scale, None, 0.0), empty(channels(source))),
    };

    let mut ask = None;
    let mut bars: Option<Rect> = None;
    for (at, look) in looks.iter().enumerate() {
        let row = Row { source, at, is_only: looks.len() == 1, scale: &scale, size };
        let (asked, bar) = row.show(ui, look, told, off);
        ask = ask.or(asked);
        bars = Some(bar);
    }
    if let (Size::Large, Some(bar)) = (size, bars) {
        axis(ui, &scale, bar);
    }
    ask
}

/// The channels `source` tells it has; 1 for one that tells none.
// spirit-level: allow(exact-units-plain-number) the length of a list
fn channels(source: &SourceInfoOwned) -> usize {
    let told = source.takes.as_ref().and_then(|takes| takes.channels);
    told.map_or(1, |channels| usize::from(channels.get()).max(1))
}

/// `channels` channels nothing is heard of.
// spirit-level: allow(exact-units-plain-number) the length of a list
fn empty(channels: usize) -> Vec<Look> {
    vec![Look { level: None, number: NOTHING.to_owned(), tone: Tone::Good }; channels]
}

/// The channels of `heard` as this frame shows them, on their scale; asks for the next frame while a bar moves.
// spirit-level: allow(exact-units-plain-number) the length of a list
fn looks(ui: &Ui, heard: &mut Heard, told: Told<'_>, channels: usize) -> (Scale, Vec<Look>) {
    let mut bars = std::mem::take(&mut heard.bars);
    for (channel, given) in heard.channels() {
        bars.see(channel, given);
    }
    let first = heard.channels().next().map(|(_, given)| given);
    let scale = Scale::of(told.scale, first, bars.seen);
    let mut looks: Vec<Look> = heard.channels().map(|(channel, given)| now(heard, channel, given, &scale, told)).collect();
    if looks.is_empty() {
        looks = empty(channels);
    }
    if bars.advance(&mut looks, ui.input(|input| input.time)) {
        ui.ctx().request_repaint();
    }
    heard.bars = bars;
    (scale, looks)
}

/// One channel of an input, as a row.
struct Row<'a> {
    source: &'a SourceInfoOwned,
    /// The channel, counted from 0.
    // spirit-level: allow(exact-units-plain-number) the place of a channel in a list
    at: usize,
    /// Whether the input has no other channel: then nothing is ticked.
    is_only: bool,
    scale: &'a Scale,
    size: Size,
}

impl Row<'_> {
    /// What the row is called on hover and for a screen reader.
    fn name(&self) -> String {
        if self.is_only {
            self.source.name.to_string()
        } else {
            format!("{}, channel {}", self.source.name.as_str(), self.at + 1)
        }
    }

    /// Draws `look`; what the tick asked for, and where the bar is.
    fn show(&self, ui: &mut Ui, look: &Look, told: Told<'_>, off: Option<&str>) -> (Option<Ask>, Rect) {
        let t = ui.tokens();
        let height = self.size.bar().max(ui.spacing().interact_size.y);
        ui.horizontal(|ui| {
            let ask = self.channel(ui, height, off);
            let font = number_font(ui.ctx(), self.size.number(&t));
            let small = t.type_scale.caption.font_id();
            let number = text_width(ui, &self.scale.widest(), &font);
            let unit = text_width(ui, self.scale.unit(), &small);
            let gaps = 2.0 * ui.spacing().item_spacing.x;
            let width = (ui.available_width() - number - unit - gaps).max(40.0);

            let (cell, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
            let bar = Rect::from_center_size(cell.center(), vec2(width, self.size.bar()));
            paint(ui, &t, bar, look, self.scale, told);
            self.describe_bar(look, response);

            let (cell, response) = ui.allocate_exact_size(vec2(number, height), Sense::hover());
            let ink = if look.level.is_some() { t.colors.text } else { t.colors.text_muted };
            ui.painter().text(cell.right_center(), Align2::RIGHT_CENTER, &look.number, font, ink);
            self.describe_number(look, response);

            let (cell, _) = ui.allocate_exact_size(vec2(unit, height), Sense::hover());
            ui.painter()
                .text(cell.left_center(), Align2::LEFT_CENTER, self.scale.unit(), small, t.colors.text_muted);
            (ask, bar)
        })
        .inner
    }

    /// The channel's name, with its tick where the input has several.
    fn channel(&self, ui: &mut Ui, height: f32, off: Option<&str>) -> Option<Ask> {
        let width = self.size.name();
        ui.allocate_ui_with_layout(vec2(width, height), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(width);
            match &self.source.takes {
                Some(takes) if !self.is_only => self.tick(ui, takes, off),
                _ => {
                    let words = if self.is_only {
                        "Level".to_owned()
                    } else {
                        format!("Channel {}", self.at + 1)
                    };
                    let shown = ui.muted_label(words);
                    Tip::new(self.name()).show(shown);
                    None
                }
            }
        })
        .inner
    }

    fn tick(&self, ui: &mut Ui, takes: &SourceTakesOwned, off: Option<&str>) -> Option<Ask> {
        let was_on = !is_off(&takes.layout, self.at);
        let mut on = was_on;
        let what = if was_on {
            "is recorded. Click to leave it out."
        } else {
            "is left out. Click to record it."
        };
        let why = off.or_else(|| stuck(takes, self.at));
        let check = Checkbox::new(&mut on, format!("Channel {}", self.at + 1))
            .tooltip(format!("{} {what}", self.name()))
            .disabled_because(why);
        ui.add(check)
            .changed()
            .then(|| turned(takes, self.at, on))
            .flatten()
            .map(|layout| Ask::LayOut(self.source.source.clone(), layout))
    }

    fn describe_bar(&self, look: &Look, response: Response) {
        let name = self.name();
        response.widget_info(|| {
            let mut info = WidgetInfo::labeled(WidgetType::ProgressIndicator, true, format!("Level of {name}"));
            info.value = look.level.map(|level| f64::from(level.average));
            info
        });
        Tip::new(name).text(self.scale.bar_tip()).show(response);
    }

    fn describe_number(&self, look: &Look, response: Response) {
        let shown = match look.level {
            Some(_) => format!("{} {}", look.number, self.scale.unit()),
            None => look.number.clone(),
        };
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &shown));
        let nothing = look.level.is_none().then_some("Nothing is heard of this input now");
        Tip::new(self.name()).text(self.scale.number_tip()).foot(nothing).show(response);
    }
}

/// The width `text` takes in `font`, in points.
fn text_width(ui: &Ui, text: &str, font: &FontId) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), font.clone(), ui.visuals().text_color())
        .size()
        .x
        .ceil()
}

/// Paints the scale of a bar and `look` on it.
fn paint(ui: &Ui, t: &Tokens, bar: Rect, look: &Look, scale: &Scale, told: Told<'_>) {
    let painter = ui.painter().with_clip_rect(bar.intersect(ui.clip_rect()));
    painter.rect_filled(bar, t.radius.s, t.colors.line);
    let x = |share: f32| bar.left() + bar.width() * share;
    let start = x(scale.start());
    let color = look.tone.color(t);
    let parts = look.level.map(|level| [(level.peak, color.gamma_multiply(0.4)), (level.average, color)]);
    for (share, color) in parts.into_iter().flatten() {
        let end = x(share);
        let filled = Rect::from_min_max(pos2(start.min(end), bar.top()), pos2(start.max(end), bar.bottom()));
        painter.rect_filled(filled, 0.0, color);
    }
    if *scale == Scale::Sound {
        // Over the bar, so the zone shows while the level is in it.
        let (lower, upper) = told.settings.level_zone();
        for end in [lower, upper] {
            painter.vline(x(scale.share(db(end))), bar.y_range(), Stroke::new(t.stroke.thin, t.colors.text_muted));
        }
    }
    if let Some(held) = look.level.and_then(|level| level.held) {
        let x = x(held).clamp(bar.left() + 1.0, bar.right() - 1.0);
        painter.vline(x, bar.y_range(), Stroke::new(2.0, t.colors.text));
    }
}

/// The numbers of `scale` under the last `bar`.
fn axis(ui: &mut Ui, scale: &Scale, bar: Rect) {
    let t = ui.tokens();
    let marks: Vec<(f32, String)> = match scale {
        Scale::Sound => AXIS_DB.iter().map(|&at| (scale.share(at), format!("{at:.0}").replace('-', "−"))).collect(),
        Scale::Value { low, high, .. } => vec![(0.0, scale.number(*low)), (1.0, scale.number(*high))],
        Scale::Items { high } => vec![(0.0, scale.number(0.0)), (1.0, scale.number(*high))],
    };
    let step = &t.type_scale.caption;
    let size = vec2(ui.available_width(), step.line_height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    for (share, text) in marks {
        let at = pos2(bar.left() + bar.width() * share, rect.top());
        ui.painter().text(at, Align2::CENTER_TOP, text, step.font_id(), t.colors.text_muted);
    }
    Tip::new("The scale").text(format!("In {}", scale.unit())).show(response);
}

/// Why the tick of `channel` does not turn; `None` when it does.
// spirit-level: allow(exact-units-plain-number) the place of a channel in a list
fn stuck(takes: &SourceTakesOwned, channel: usize) -> Option<&'static str> {
    if is_off(&takes.layout, channel) {
        return None;
    }
    let all = takes.channels.map_or(0, |channels| usize::from(channels.get()));
    let on = (0..all).filter(|&at| !is_off(&takes.layout, at)).count();
    if on <= 1 {
        Some("The only channel on: a recording needs one")
    } else if takes.layout.off.len() >= TAKE_CHANNELS_OFF_MAX {
        Some("As many channels are off as a layout holds")
    } else {
        None
    }
}

/// The layout of `takes` with `channel` turned `on` or off; `None` for more channels off than a layout holds.
// spirit-level: allow(exact-units-plain-number) the place of a channel in a list
fn turned(takes: &SourceTakesOwned, channel: usize, on: bool) -> Option<sw_api::sw_session_api::TakeLayoutOwned> {
    let channel = u16::try_from(channel).ok()?;
    let mut layout = takes.layout.clone();
    let mut off: Vec<_> = layout.off.iter().copied().filter(|off| off.get() != channel).collect();
    if !on {
        off.push(Index::new(channel));
    }
    off.sort_unstable_by_key(|off| off.get());
    layout.off = MaxLen::new(off).ok()?;
    Some(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn look(share: f32, number: &str) -> Look {
        let level = Level { peak: share, average: share, held: Some(share) };
        Look { level: Some(level), number: number.to_owned(), tone: Tone::Good }
    }

    #[test]
    fn a_peak_falls_slowly_and_an_average_glides() {
        let from = Level { peak: 0.9, average: 0.8, held: None };
        let to = Level { peak: 0.1, average: 0.1, held: None };
        let next = from.toward(to, 0.1);
        assert!((0.86..0.9).contains(&next.peak), "{next:?}");
        assert!((0.1..0.4).contains(&next.average), "{next:?}");
        assert_eq!(from.toward(to, 60.0), to);
        assert_eq!(to.toward(from, 0.0).peak, 0.9, "a louder peak shows at once");
    }

    #[test]
    fn a_number_is_written_four_times_a_second_and_goes_at_once() {
        let mut bars = Bars::default();
        let mut shown = |now: f64, look: Look| {
            let mut looks = [look];
            bars.advance(&mut looks, now);
            let [look] = looks;
            look.number
        };
        assert_eq!(shown(0.0, look(0.5, "−40.0")), "−40.0");
        assert_eq!(shown(0.2, look(0.5, "−30.0")), "−40.0");
        assert_eq!(shown(0.3, look(0.5, "−30.0")), "−30.0");
        let nothing = Look { level: None, number: NOTHING.to_owned(), tone: Tone::Good };
        assert_eq!(shown(0.31, nothing), NOTHING);
    }
}
