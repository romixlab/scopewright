//! The arrows, the colours and the path in the text of a pose set, read and written.

use super::AXES;
use super::nodes::{Fault, Word, Words, unknown};
use super::read::{held, number_pick, sense, track};
use super::write::{add, add_number, number, quoted, track as track_text, word};
use crate::shown::{ARROW_SCALE, arrow_at, check_arrow, check_colour, check_scale, check_trace, is_torque};
use crate::span::{MILLISECOND, SECOND, number_of, span_of};
use crate::units::{Sort, UNITS, amount};
use kdl::KdlNode;
use sw_api_types::SessionSpan;
use sw_poses_api::{
    ARROW_LANES_MAX, ArrowBindingOwned, ArrowLaneOwned, ArrowPlaceOwned, ArrowScale, ArrowShows, ColourBindingOwned, ColourLaneOwned,
    POSE_ARROWS_MAX, POSE_JOINTS_MAX, PoseAmount, PoseLength, PosePoint, PoseSetOwned, Sense, TRACE_SPAN, TraceBindingOwned, TurnAxis,
};
use ww_api::prelude::MaxLen;

/// The words for a kind of arrow.
const KINDS: [(&str, ArrowShows); 2] = [("force", ArrowShows::Force), ("torque", ArrowShows::Torque)];
/// The words for the axes a force is along.
const FRAMES: [(&str, ArrowShows); 2] = [("part", ArrowShows::Force), ("world", ArrowShows::ForceInWorld)];
/// The node of a lane along the axis of its joint.
const OWN_AXIS: &str = "axis";
/// The units of a time.
const TIMES: [(&str, SessionSpan); 2] = [("s", SECOND), ("ms", MILLISECOND)];

/// Takes `node` into `set`; false where it is none of these.
pub(super) fn read(node: &KdlNode, set: &mut PoseSetOwned) -> Result<bool, Fault> {
    match node.name().value() {
        "arrow" => add_arrow(node, set)?,
        "arrow-scale" => add_scale(node, set)?,
        "colour" => add_colour(node, set)?,
        "trace" => add_trace(node, set)?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn add_arrow(node: &KdlNode, set: &mut PoseSetOwned) -> Result<(), Fault> {
    let mut words = Words::of(node)?;
    let shows = shows(&mut words)?;
    let arrow = ArrowBindingOwned {
        place: place(&mut words)?,
        shows,
        lanes: lanes(node)?,
        unit: unit(&mut words)?,
    };
    check_arrow(&arrow).map_err(|why| words.fault(why))?;
    if arrow_at(set, (&arrow.place, arrow.shows)).is_some() {
        return Err(words.fault("this arrow is there twice"));
    }
    if set.arrows.len() >= POSE_ARROWS_MAX {
        return Err(words.fault(format!("a pose set binds at most {POSE_ARROWS_MAX} arrows")));
    }
    words.finish(true)?;
    set.arrows.push(arrow);
    Ok(())
}

/// What an arrow with these words shows: a force along the axes of its part or of the world, or a torque.
fn shows(words: &mut Words<'_>) -> Result<ArrowShows, Fault> {
    let kind = words.argument().ok_or_else(|| words.fault("an arrow is a force or a torque"))?;
    let shows = kind.one_of(&KINDS)?;
    let Some(frame) = words.property("frame") else { return Ok(shows) };
    let along = frame.one_of(&FRAMES)?;
    if is_torque(shows) {
        return Err(frame.fault("a torque turns about the axis of its joint, whatever the world is"));
    }
    Ok(along)
}

/// The joint or the part the words name.
fn place(words: &mut Words<'_>) -> Result<ArrowPlaceOwned, Fault> {
    match (words.property("joint"), words.property("part")) {
        (Some(joint), None) => Ok(ArrowPlaceOwned::Joint(held(&joint, joint.text()?)?)),
        (None, Some(part)) => Ok(ArrowPlaceOwned::Part(held(&part, part.text()?)?)),
        _ => Err(words.fault("an arrow has either \"joint=\" or \"part=\"")),
    }
}

/// The unit the words say; empty where they say none.
fn unit<const N: usize>(words: &mut Words<'_>) -> Result<MaxLen<String, N>, Fault> {
    let unit = words.property("unit").map(|unit| held(&unit, unit.text()?)).transpose()?;
    Ok(unit.unwrap_or_default())
}

/// The lanes in the block of the arrow `node`.
fn lanes(node: &KdlNode) -> Result<MaxLen<Vec<ArrowLaneOwned>, ARROW_LANES_MAX>, Fault> {
    let mut lanes = MaxLen::<Vec<ArrowLaneOwned>, ARROW_LANES_MAX>::default();
    for child in node.iter_children() {
        let mut words = Words::of(child)?;
        let axis = axis(child)?;
        if lanes.len() >= ARROW_LANES_MAX {
            return Err(words.fault(format!("an arrow has at most {ARROW_LANES_MAX} lanes")));
        }
        let source = track(&mut words)?;
        let number = number_pick(&mut words)?;
        let sense = words.property("sign").map(|sign| sense(&sign)).transpose()?.unwrap_or(Sense::With);
        words.finish(false)?;
        lanes.push(ArrowLaneOwned { axis, source, number, sense });
    }
    Ok(lanes)
}

/// The axis the name of `node` says; `None` for that of the joint.
fn axis(node: &KdlNode) -> Result<Option<TurnAxis>, Fault> {
    let name = node.name().value();
    if name == OWN_AXIS {
        return Ok(None);
    }
    let axis = AXES.iter().find(|(letter, _)| name.chars().eq([*letter]));
    axis.map(|(_, axis)| Some(*axis)).ok_or_else(|| unknown(node, "x, y, z, axis"))
}

fn add_scale(node: &KdlNode, set: &mut PoseSetOwned) -> Result<(), Fault> {
    let mut words = Words::of(node)?;
    if set.arrow_scale != ARROW_SCALE {
        return Err(words.fault("the scale of the arrows is there twice"));
    }
    let force = length(&mut words, "force")?.unwrap_or(ARROW_SCALE.force);
    let torque = length(&mut words, "torque")?.unwrap_or(ARROW_SCALE.torque);
    let scale = ArrowScale { force, torque };
    check_scale(scale).map_err(|why| words.fault(why))?;
    words.finish(false)?;
    set.arrow_scale = scale;
    Ok(())
}

/// The length `name` of the words, such as (mm)10.
fn length(words: &mut Words<'_>, name: &'static str) -> Result<Option<PoseLength>, Fault> {
    let Some(word) = words.property(name) else { return Ok(None) };
    let (unit, number) = word.with_unit()?;
    let given = PoseAmount { number, unit: word.meaning(unit, &UNITS)? };
    let length = amount(given, Sort::Length).ok().filter(|length| length.is_finite());
    length
        .map(|length| Some(PoseLength::bounded(length)))
        .ok_or_else(|| word.fault("it is a length, such as (mm)10"))
}

fn add_colour(node: &KdlNode, set: &mut PoseSetOwned) -> Result<(), Fault> {
    let mut words = Words::of(node)?;
    if set.colour.is_some() {
        return Err(words.fault("one quantity colours a robot, and this is the second"));
    }
    let colour = quantity(node, &mut words)?;
    check_colour(&colour).map_err(|why| words.fault(why))?;
    words.finish(true)?;
    set.colour = Some(colour);
    Ok(())
}

/// The quantity `node` with these words, unchecked.
fn quantity(node: &KdlNode, words: &mut Words<'_>) -> Result<ColourBindingOwned, Fault> {
    let name = words.argument().ok_or_else(|| words.fault("the quantity has a name, such as \"temperature\""))?;
    Ok(ColourBindingOwned {
        name: held(&name, name.text()?)?,
        low: words.required("low")?.number()?,
        high: words.required("high")?.number()?,
        unit: unit(words)?,
        parts: coloured(node)?,
    })
}

/// The parts in the block of the quantity `node`.
fn coloured(node: &KdlNode) -> Result<MaxLen<Vec<ColourLaneOwned>, POSE_JOINTS_MAX>, Fault> {
    let mut parts = MaxLen::<Vec<ColourLaneOwned>, POSE_JOINTS_MAX>::default();
    for child in node.iter_children() {
        if parts.len() >= POSE_JOINTS_MAX {
            return Err(Words::of(child)?.fault(format!("a pose set colours at most {POSE_JOINTS_MAX} parts")));
        }
        parts.push(coloured_part(child)?);
    }
    Ok(parts)
}

/// The part `node` names, and the number that colours it.
fn coloured_part(node: &KdlNode) -> Result<ColourLaneOwned, Fault> {
    if node.name().value() != "part" {
        return Err(unknown(node, "part"));
    }
    let mut words = Words::of(node)?;
    let part = words.argument().ok_or_else(|| words.fault("a part has a name"))?;
    let part = held(&part, part.text()?)?;
    let lane = ColourLaneOwned {
        part,
        source: track(&mut words)?,
        number: number_pick(&mut words)?,
    };
    words.finish(false)?;
    Ok(lane)
}

fn add_trace(node: &KdlNode, set: &mut PoseSetOwned) -> Result<(), Fault> {
    let mut words = Words::of(node)?;
    if set.trace.is_some() {
        return Err(words.fault("the path of one point is drawn, and this is the second"));
    }
    let part = words.required("part")?;
    let part = held(&part, part.text()?)?;
    let point = traced_point(&mut words)?;
    let span = words.property("span").map(|span| time(&span)).transpose()?.unwrap_or(TRACE_SPAN);
    let trace = TraceBindingOwned { part, point, span };
    check_trace(&trace).map_err(|why| words.fault(why))?;
    words.finish(false)?;
    set.trace = Some(trace);
    Ok(())
}

/// The point the words name; the origin of its part where they say nothing.
fn traced_point(words: &mut Words<'_>) -> Result<PosePoint, Fault> {
    let mut along = |name| length(words, name).map(|length| length.unwrap_or(PoseLength::bounded(0.0)));
    Ok(PosePoint { x: along("x")?, y: along("y")?, z: along("z")? })
}

/// The time `word` says, such as (s)5.
fn time(word: &Word<'_>) -> Result<SessionSpan, Fault> {
    let (unit, number) = word.with_unit()?;
    span_of(number, word.meaning(unit, &TIMES)?).ok_or_else(|| word.fault("it is a time, such as (s)5"))
}

/// Adds what `set` shows beside its pose; `None` where it holds something of a later version.
pub(super) fn write(text: &mut String, set: &PoseSetOwned) -> Option<()> {
    set.arrows.iter().try_for_each(|arrow| arrow_block(text, arrow))?;
    if set.arrow_scale != ARROW_SCALE {
        text.push_str("    arrow-scale");
        add(text, "force", &metres(set.arrow_scale.force));
        add(text, "torque", &metres(set.arrow_scale.torque));
        text.push('\n');
    }
    set.colour.as_ref().map_or(Some(()), |colour| colour_block(text, colour))?;
    if let Some(trace) = &set.trace {
        trace_line(text, trace);
    }
    Some(())
}

fn metres(length: PoseLength) -> String {
    format!("(m){}", number(length.get()))
}

fn arrow_block(text: &mut String, arrow: &ArrowBindingOwned) -> Option<()> {
    text.push_str("    arrow ");
    text.push_str(if is_torque(arrow.shows) { "torque" } else { "force" });
    match &arrow.place {
        ArrowPlaceOwned::Joint(name) => add(text, "joint", &quoted(name.as_str())),
        ArrowPlaceOwned::Part(name) => add(text, "part", &quoted(name.as_str())),
        ArrowPlaceOwned::Unknown(_) => return None,
    }
    match arrow.shows {
        ArrowShows::ForceInWorld => add(text, "frame", word(&FRAMES, arrow.shows)?),
        ArrowShows::Force | ArrowShows::Torque => {}
        ArrowShows::Unknown(_) => return None,
    }
    if !arrow.unit.is_empty() {
        add(text, "unit", &quoted(arrow.unit.as_str()));
    }
    text.push_str(" {\n");
    arrow.lanes.iter().try_for_each(|lane| arrow_lane(text, lane))?;
    text.push_str("    }\n");
    Some(())
}

/// The line of one number of an arrow.
fn arrow_lane(text: &mut String, lane: &ArrowLaneOwned) -> Option<()> {
    text.push_str("        ");
    match lane.axis {
        None => text.push_str(OWN_AXIS),
        Some(axis) => text.push(AXES.iter().find(|(_, own)| *own == axis)?.0),
    }
    add(text, "track", &track_text(lane.source.role.0.as_str(), lane.source.path.as_str()));
    add_number(text, &lane.number)?;
    match lane.sense {
        Sense::With => {}
        Sense::Against => add(text, "sign", "-1"),
        Sense::Unknown(_) => return None,
    }
    text.push('\n');
    Some(())
}

fn colour_block(text: &mut String, colour: &ColourBindingOwned) -> Option<()> {
    text.push_str("    colour ");
    text.push_str(&quoted(colour.name.as_str()));
    add(text, "low", &number(colour.low));
    add(text, "high", &number(colour.high));
    if !colour.unit.is_empty() {
        add(text, "unit", &quoted(colour.unit.as_str()));
    }
    if colour.parts.is_empty() {
        text.push('\n');
        return Some(());
    }
    text.push_str(" {\n");
    for lane in colour.parts.iter() {
        text.push_str("        part ");
        text.push_str(&quoted(lane.part.as_str()));
        add(text, "track", &track_text(lane.source.role.0.as_str(), lane.source.path.as_str()));
        add_number(text, &lane.number)?;
        text.push('\n');
    }
    text.push_str("    }\n");
    Some(())
}

fn trace_line(text: &mut String, trace: &TraceBindingOwned) {
    text.push_str("    trace");
    add(text, "part", &quoted(trace.part.as_str()));
    for (name, along) in [("x", trace.point.x), ("y", trace.point.y), ("z", trace.point.z)] {
        if along.get() != 0.0 {
            add(text, name, &metres(along));
        }
    }
    add(text, "span", &format!("(s){}", number(number_of(trace.span, SECOND))));
    text.push('\n');
}
