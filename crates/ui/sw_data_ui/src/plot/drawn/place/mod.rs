//! Where what is drawn lies in the area of a plot, what is under a pointer, and what a move makes of an item.
//!
//! Plain functions over the mapping of the axes. Everything is in points from the upper left of the area. An axis may
//! rise or fall to the right: the lower end of a region is where the axis has it, at the left or at the right.

use super::Drawn;
use super::item::{Item, Kind};
use egui::{Pos2, Rect, pos2, vec2};
use eventfull_dataset_view::{Scale, ValueAxis};
use eventfull_table_api::{DrawnBand, Region};

/// The height of the handles, which lie along the upper edge of the area.
pub(super) const RAIL: f32 = 14.0;
/// The least width of a handle, and the side of the one of a height.
pub(super) const KNOB: f32 = 10.0;
/// Half the width of a new region or band, as a share of the area's.
const NEW_HALF: f64 = 0.1;
/// The narrowest gap between two items that a new one is put in, in points.
const GAP_LEAST: f64 = 16.0;

/// The axes that things are drawn against.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Axes {
    /// From the left end to the right.
    pub(super) across: ValueAxis,
    /// The axis of heights, from the bottom to the top.
    pub(super) up: ValueAxis,
}

/// The part of an item that a handle moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Part {
    /// The edge at its lower value.
    Low,
    /// The edge at its upper value.
    High,
    /// All of it: a place, a region, the middle of a band.
    Whole,
    /// The height of a band.
    Height,
}

/// A handle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Handle {
    /// Which item it is of.
    pub(super) at: usize,
    pub(super) part: Part,
    pub(super) rect: Rect,
    /// Whether what it moves lies outside the shown span; it stands at the edge of the area then.
    pub(super) is_beyond: bool,
}

/// An item as it is drawn, clipped to the area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Shade {
    pub(super) at: usize,
    pub(super) left: f32,
    pub(super) right: f32,
    /// The edges, and the place or the middle of a band, those in the area.
    pub(super) lines: [Option<f32>; 2],
    pub(super) middle: Option<f32>,
    /// The height of a band; `None` where it has none or it is found by itself.
    pub(super) height: Option<f32>,
}

impl Item {
    /// Its lower and its upper value along the axis across.
    fn ends(self) -> (f64, f64) {
        match self {
            Self::Place(place) => (place, place),
            Self::Region(region) => (region.from, region.to),
            Self::Band(band) => (band.place - band.width / 2.0, band.place + band.width / 2.0),
        }
    }
}

/// Where `value` lies along `axis`. What a log axis has no place for lies endlessly far beyond its low end.
fn px(axis: &ValueAxis, value: f64) -> f64 {
    let low = if axis.range.hi < axis.range.lo {
        f64::INFINITY
    } else {
        f64::NEG_INFINITY
    };
    axis.px(value).unwrap_or(low)
}

/// How much the value changes over a point of `axis` about `at` points along it.
fn worth(axis: &ValueAxis, at: f64) -> f64 {
    let across = (axis.value(at + 0.5) - axis.value(at - 0.5)).abs();
    match axis.scale {
        Scale::Linear => across,
        // a steep log axis changes by more than the value over a point
        Scale::Log => across.min(axis.value(at).abs()),
    }
}

/// How much `value` changes over a point of `axis`: the step of a field.
pub(super) fn step(axis: &ValueAxis, value: f64) -> f64 {
    let step = worth(axis, px(axis, value).clamp(0.0, axis.len_px));
    if step.is_finite() && step > 0.0 { step } else { 1.0 }
}

/// `value` with no more digits than a tenth of `step` needs, so that a field does not show the noise of a hand.
fn rounded(value: f64, step: f64) -> f64 {
    let power = step.abs().log10().floor() - 1.0;
    if !power.is_finite() {
        return value;
    }
    let scale = 10f64.powi(power.abs() as i32);
    let round = if power < 0.0 {
        (value * scale).round() / scale
    } else {
        (value / scale).round() * scale
    };
    if round.is_finite() { round } else { value }
}

/// The value `at` points along `axis`, rounded to less than a point.
fn value(axis: &ValueAxis, at: f64) -> f64 {
    let exact = axis.value(at);
    let round = rounded(exact, worth(axis, at));
    let is_placed = axis.scale == Scale::Linear || round > 0.0;
    if is_placed { round } else { exact }
}

/// The value `by` points along `axis` from the value `from`; `None` where the axis has no place for either.
fn shifted(axis: &ValueAxis, from: f64, by: f64) -> Option<f64> {
    let is_placed = |value: &f64| value.is_finite() && (axis.scale == Scale::Linear || *value > 0.0);
    Some(value(axis, axis.px(from)? + by)).filter(is_placed)
}

/// `region` moved by `by` points: on a linear axis it keeps its width, on a log axis its ratio.
fn region_moved(axis: &ValueAxis, region: Region, by: f64) -> Option<Region> {
    let (from, to) = (shifted(axis, region.from, by), shifted(axis, region.to, by));
    let width = region.to - region.from;
    let fine = |value: f64| rounded(value, step(axis, value));
    Some(match (axis.scale, from, to) {
        (Scale::Log, Some(from), Some(to)) => Region { from, to },
        // the lower end has no place on a log axis, the upper one has
        (_, None, to) => Region { from: fine(to? - width).min(to?), to: to? },
        (_, Some(from), _) => Region { from, to: fine(from + width).max(from) },
    })
}

/// `region` with its `part` moved by `by` points. An end goes no further than the other one.
fn region_part(axis: &ValueAxis, region: Region, part: Part, by: f64) -> Option<Region> {
    match part {
        Part::Whole => region_moved(axis, region, by),
        Part::Low => Some(Region { from: shifted(axis, region.from, by)?.min(region.to), ..region }),
        Part::High => Some(Region { to: shifted(axis, region.to, by)?.max(region.from), ..region }),
        Part::Height => None,
    }
}

/// `band` with its `part` moved by `by` points.
fn band_part(axes: &Axes, band: DrawnBand, part: Part, by: f64) -> Option<DrawnBand> {
    match part {
        Part::Whole => Some(DrawnBand { place: shifted(&axes.across, band.place, by)?, ..band }),
        Part::Low | Part::High => band_widened(&axes.across, band, part, by),
        Part::Height => Some(DrawnBand { height: Some(shifted(&axes.up, band.height?, by)?), ..band }),
    }
}

/// `band` with the edge `part` moved by `by` points. Its middle stays, and the other edge goes as far the other way.
fn band_widened(axis: &ValueAxis, band: DrawnBand, part: Part, by: f64) -> Option<DrawnBand> {
    let (low, high) = Item::Band(band).ends();
    let edge = shifted(axis, if part == Part::Low { low } else { high }, by)?;
    let half = if part == Part::Low { band.place - edge } else { edge - band.place };
    let least = step(axis, edge);
    // one narrower than a point does not get wider by an edge that goes inwards
    Some(DrawnBand {
        width: rounded(2.0 * half, least).max(least.min(band.width)),
        ..band
    })
}

/// `item` with its `part` moved by `by` points: to the right, or up for a height. `None` where the axis has no place
/// for that part, or the numbers would not be right.
pub(super) fn moved(item: Item, part: Part, axes: &Axes, by: f64) -> Option<Item> {
    if by == 0.0 {
        return Some(item);
    }
    let across = &axes.across;
    let moved = match item {
        Item::Place(place) if part == Part::Whole => Item::Place(shifted(across, place, by)?),
        Item::Place(_) => return None,
        Item::Region(region) => Item::Region(region_part(across, region, part, by)?),
        Item::Band(band) => Item::Band(band_part(axes, band, part, by)?),
    };
    moved.is_right().then_some(moved)
}

/// A new item of `kind` about `at` points along `axis`, up to `half` points to each side.
pub(super) fn new_item(kind: Kind, axis: &ValueAxis, at: f64, half: f64) -> Option<Item> {
    let ends = [at - half, at + half].map(|end| value(axis, end.clamp(0.0, axis.len_px)));
    let [a, b] = ends;
    let (from, to) = (a.min(b), a.max(b));
    let item = match kind {
        Kind::Place => Item::Place(value(axis, at)),
        Kind::Region => Item::Region(Region { from, to }),
        Kind::Band => {
            let least = worth(axis, at);
            let width = rounded(to - from, least).max(least);
            Item::Band(DrawnBand { place: value(axis, at), width, height: None })
        }
    };
    item.is_right().then_some(item)
}

/// How far a new item about a pointer reaches to each side.
pub(super) fn new_half(axis: &ValueAxis) -> f64 {
    axis.len_px * NEW_HALF
}

/// Where a new item goes that no pointer placed, and how far it reaches to each side: the middle of the widest gap
/// between `items`, or that of the area where there is none.
pub(super) fn free_place(axis: &ValueAxis, items: &[Item]) -> (f64, f64) {
    let mut taken: Vec<_> = items.iter().map(|item| span(*item, axis)).filter(|span| is_shown(*span, axis)).collect();
    taken.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut reach, mut widest) = (0.0_f64, (0.0, 0.0));
    for (left, right) in taken.into_iter().chain([(axis.len_px, axis.len_px)]) {
        if left - reach > widest.1 - widest.0 {
            widest = (reach, left);
        }
        reach = reach.max(right);
    }
    let gap = widest.1 - widest.0;
    if gap < GAP_LEAST {
        return (axis.len_px / 2.0, new_half(axis));
    }
    (f64::midpoint(widest.0, widest.1), new_half(axis).min(gap / 4.0))
}

/// The left and the right end of `item`; either may lie outside the area.
fn span(item: Item, axis: &ValueAxis) -> (f64, f64) {
    let (low, high) = item.ends();
    let (low, high) = (px(axis, low), px(axis, high));
    (low.min(high), low.max(high))
}

/// Whether some of `span` lies in the area.
fn is_shown((left, right): (f64, f64), axis: &ValueAxis) -> bool {
    right >= 0.0 && left <= axis.len_px
}

/// Whether some of `item` lies in the shown span.
pub(super) fn is_in_view(item: Item, axis: &ValueAxis) -> bool {
    is_shown(span(item, axis), axis)
}

/// The stretch from `left` to `right`, moved into 0 to `len` where it sticks out.
fn pushed_in(left: f64, right: f64, len: f64) -> (f32, f32) {
    let wide = right - left;
    let left = left.min(len - wide).max(0.0);
    (left as f32, (left + wide) as f32)
}

/// The handle of all of `item`: a bar as long as what shows of it.
fn grip(at: usize, item: Item, axis: &ValueAxis) -> Handle {
    let (len, knob) = (axis.len_px, f64::from(KNOB));
    let (left, right) = span(item, axis);
    let (from, to) = (left.clamp(0.0, len), right.clamp(0.0, len));
    let half = ((to - from) / 2.0).max(knob / 2.0);
    let middle = f64::midpoint(from, to);
    let (from, to) = pushed_in(middle - half, middle + half, len);
    let rect = Rect::from_x_y_ranges(from..=to, 0.0..=RAIL);
    let is_beyond = !is_shown((left, right), axis);
    Handle { at, part: Part::Whole, rect, is_beyond }
}

/// The handle of the edge `part` of `item`, outside of the edge so that both edges and the bar between them can be
/// taken however narrow the item is. `None` where the axis has no place for the edge.
fn edge(at: usize, item: Item, part: Part, axis: &ValueAxis) -> Option<Handle> {
    let (low, high) = item.ends();
    let (own, other) = if part == Part::Low { (low, high) } else { (high, low) };
    let place = axis.px(own)?;
    // of two edges in one place the lower value is at the left, as on an axis that rises
    let is_left = place < px(axis, other) || (own == other && part == Part::Low);
    let (len, knob) = (axis.len_px, f64::from(KNOB));
    let shown = place.clamp(0.0, len);
    let (from, to) = if is_left {
        pushed_in(shown - knob, shown, len)
    } else {
        pushed_in(shown, shown + knob, len)
    };
    let rect = Rect::from_x_y_ranges(from..=to, 0.0..=RAIL);
    Some(Handle { at, part, rect, is_beyond: place < 0.0 || place > len })
}

/// The handle of the height of `item`, at its middle. `None` where the height is found by itself, or the axis has no
/// place for it: a hand could not move it, the field can.
fn height(at: usize, item: Item, axes: &Axes) -> Option<Handle> {
    let Item::Band(DrawnBand { place, height: Some(height), .. }) = item else {
        return None;
    };
    let (x, y) = (px(&axes.across, place), axes.up.px(height)?);
    let (wide, high) = (axes.across.len_px, axes.up.len_px);
    let middle = pos2(x.clamp(0.0, wide) as f32, (high - y.clamp(0.0, high)) as f32);
    let is_beyond = !(0.0..=high).contains(&y) || !(0.0..=wide).contains(&x);
    let rect = Rect::from_center_size(middle, vec2(KNOB, KNOB));
    Some(Handle { at, part: Part::Height, rect, is_beyond })
}

/// Every handle, in the order the keyboard goes through them. The item `chosen` has all of its own, at the edge of the
/// area where it is outside; of the others those in the area are here, without heights.
pub(super) fn handles(drawn: &Drawn, axes: &Axes, chosen: Option<usize>) -> Vec<Handle> {
    let mut handles = Vec::new();
    for (at, item) in drawn.items().into_iter().enumerate() {
        let is_chosen = chosen == Some(at);
        if !is_chosen && !is_in_view(item, &axes.across) {
            continue;
        }
        handles.push(grip(at, item, &axes.across));
        if drawn.kind() == Kind::Place {
            continue;
        }
        let edges = [Part::Low, Part::High].into_iter().filter_map(|part| edge(at, item, part, &axes.across));
        handles.extend(edges.filter(|edge| is_chosen || !edge.is_beyond));
        handles.extend(height(at, item, axes).filter(|_| is_chosen));
    }
    handles
}

/// The handle a press at `at` takes: one of the item `chosen` before others, then the narrowest, then all of an item
/// before its edge, then the one drawn last.
pub(super) fn hit(handles: &[Handle], at: Pos2, chosen: Option<usize>) -> Option<Handle> {
    let under = handles.iter().filter(|handle| handle.rect.contains(at));
    let rank = |handle: &Handle| (chosen == Some(handle.at), -handle.rect.width().round(), handle.part == Part::Whole, handle.at);
    let best = under.max_by(|a, b| {
        let (a, b) = (rank(a), rank(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)).then(a.3.cmp(&b.3))
    });
    best.copied()
}

/// The item a click at `at` chooses. Where several lie over each other each click goes one on, from the one drawn last
/// to the first and round again.
pub(super) fn next_under(handles: &[Handle], at: Pos2, chosen: Option<usize>) -> Option<usize> {
    let mut under: Vec<_> = handles.iter().filter(|handle| handle.rect.contains(at)).map(|handle| handle.at).collect();
    under.sort_unstable();
    under.dedup();
    let among = chosen.filter(|chosen| under.contains(chosen));
    let below = among.and_then(|chosen| under.iter().rev().find(|at| **at < chosen));
    below.or(under.last()).copied()
}

/// How the items in the shown span are drawn, in order.
pub(super) fn shades(drawn: &Drawn, axes: &Axes) -> Vec<Shade> {
    let len = axes.across.len_px;
    let in_area = |at: f64| (0.0..=len).contains(&at).then_some(at as f32);
    let items = drawn.items().into_iter().enumerate();
    let shown = items.filter(|(_, item)| is_in_view(*item, &axes.across));
    shown
        .map(|(at, item)| {
            let (left, right) = span(item, &axes.across);
            let (middle, height) = match item {
                Item::Place(place) => (in_area(px(&axes.across, place)), None),
                Item::Region(_) => (None, None),
                Item::Band(band) => (in_area(px(&axes.across, band.place)), band.height),
            };
            let up = height.map(|height| (axes.up.len_px - px(&axes.up, height).clamp(0.0, axes.up.len_px)) as f32);
            Shade {
                at,
                left: left.clamp(0.0, len) as f32,
                right: right.clamp(0.0, len) as f32,
                lines: [in_area(left), in_area(right)],
                middle,
                height: up,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
