//! From a text to a pose set.

use super::nodes::{Fault, Word, Words, parse, start_of, unknown};
use super::{DIRECTIONS, WORLDS, order_of};
use crate::Answer;
use crate::bound::{check_base, check_joint};
use crate::units::UNITS;
use kdl::KdlNode;
use sw_api_types::{DataPathOwned, RoleOwned, SourceRefOwned};
use sw_poses_api::{
    BaseBindingOwned, FieldNameOwned, JointBindingOwned, Mounting, NumberPickOwned, POSE_JOINTS_MAX, PoseAmount, PoseSetOwned, PoseUnit,
    Sense, TURN_NUMBERS_MAX, TurnDirection, TurnNumbersOwned, TurnOrder, WorldUp,
};
use ww_api::prelude::MaxLen;
use ww_si::{Count, Index};

/// Reads the text of a pose set.
///
/// # Errors
///
/// [sw_poses_api::PoseErrorOwned::BadText] with the line and column of the first thing wrong.
pub fn read(text: &str) -> Answer<PoseSetOwned> {
    set_of(text).map_err(|fault| fault.in_text(text))
}

fn set_of(text: &str) -> Result<PoseSetOwned, Fault> {
    let document = parse(text)?;
    let [node] = document.nodes() else {
        let at_second = document.nodes().get(1).map(|second| unknown(second, "one pose-set and nothing after it"));
        return Err(at_second.unwrap_or_else(|| Fault::at(0, "the text has no pose-set")));
    };
    if node.name().value() != "pose-set" {
        return Err(unknown(node, "pose-set"));
    }
    let mut words = Words::of(node)?;
    let model = words.required("model")?;
    let robot = DataPathOwned(held(&model, model.text()?)?);
    words.finish(true)?;
    let mut set = PoseSetOwned { robot, base: None, joints: MaxLen::default() };
    bindings(node, &mut set)?;
    Ok(set)
}

/// Takes what the block of `node` binds into `set`.
fn bindings(node: &KdlNode, set: &mut PoseSetOwned) -> Result<(), Fault> {
    for child in node.iter_children() {
        match child.name().value() {
            "base" if set.base.is_some() => return Err(Words::of(child)?.fault("the base is bound twice")),
            "base" => set.base = Some(base(child)?),
            "joint" => add_joint(child, set)?,
            _ => return Err(unknown(child, "base, joint")),
        }
    }
    Ok(())
}

fn add_joint(node: &KdlNode, set: &mut PoseSetOwned) -> Result<(), Fault> {
    let joint = joint(node)?;
    let words = Words::of(node)?;
    if set.joints.iter().any(|bound| bound.joint == joint.joint) {
        return Err(words.fault("this joint is bound twice"));
    }
    if set.joints.len() >= POSE_JOINTS_MAX {
        return Err(words.fault("a pose set binds at most 128 joints"));
    }
    set.joints.push(joint);
    Ok(())
}

/// `text` of `word`, refused where it is longer than `N` bytes.
fn held<const N: usize>(word: &Word<'_>, text: &str) -> Result<MaxLen<String, N>, Fault> {
    MaxLen::new(text.to_owned()).map_err(|_too_long| word.fault(format!("the text is longer than {N} bytes")))
}

/// The track the words name: the role of its device, `/`, and its path there.
fn track(words: &mut Words<'_>) -> Result<SourceRefOwned, Fault> {
    let word = words.required("track")?;
    let (role, path) = word
        .text()?
        .split_once('/')
        .ok_or_else(|| word.fault("a track is the role of its device, \"/\" and its path there"))?;
    Ok(SourceRefOwned { role: RoleOwned(held(&word, role)?), path: held(&word, path)? })
}

/// Which number of the track moves a joint.
fn number_pick(words: &mut Words<'_>) -> Result<NumberPickOwned, Fault> {
    Ok(match (words.property("field"), words.property("channel")) {
        (Some(_), Some(channel)) => return Err(channel.fault("a number is a field or a channel, not both")),
        (Some(field), None) => NumberPickOwned::Field(held(&field, field.text()?)?),
        (None, Some(channel)) => NumberPickOwned::Channel(Index::new(channel.whole()?)),
        (None, None) => NumberPickOwned::Whole,
    })
}

fn joint(node: &KdlNode) -> Result<JointBindingOwned, Fault> {
    let mut words = Words::of(node)?;
    let name = words.argument().ok_or_else(|| words.fault("a joint has a name"))?;
    let plain = JointBindingOwned {
        joint: held(&name, name.text()?)?,
        source: track(&mut words)?,
        number: number_pick(&mut words)?,
        unit: None,
        counts_per_turn: None,
        ratio: 1.0,
        sense: Sense::With,
        zero: super::write::NO_ZERO,
    };
    let binding = scaled(&mut words, plain)?;
    check_joint(&binding).map_err(|why| words.fault(why))?;
    words.finish(false)?;
    Ok(binding)
}

/// `binding` with what the words say of how its number becomes the value of the joint.
fn scaled(words: &mut Words<'_>, mut binding: JointBindingOwned) -> Result<JointBindingOwned, Fault> {
    binding.unit = unit(words)?;
    binding.counts_per_turn = words.property("counts-per-turn").map(|counts| counts.whole().map(Count::new)).transpose()?;
    if let Some(ratio) = words.property("ratio") {
        binding.ratio = ratio.number()?;
    }
    if let Some(sign) = words.property("sign") {
        binding.sense = sense(&sign)?;
    }
    if let Some(zero) = amount(words, "zero")? {
        binding.zero = zero;
    }
    Ok(binding)
}

fn sense(sign: &Word<'_>) -> Result<Sense, Fault> {
    match sign.whole::<i8>()? {
        1 => Ok(Sense::With),
        -1 => Ok(Sense::Against),
        _ => Err(sign.fault("the sign is 1 or -1")),
    }
}

fn unit(words: &mut Words<'_>) -> Result<Option<PoseUnit>, Fault> {
    words.property("unit").map(|unit| unit.one_of(&UNITS)).transpose()
}

fn amount(words: &mut Words<'_>, name: &'static str) -> Result<Option<PoseAmount>, Fault> {
    let Some(word) = words.property(name) else { return Ok(None) };
    let (unit, number) = word.with_unit()?;
    Ok(Some(PoseAmount { number, unit: word.meaning(unit, &UNITS)? }))
}

fn base(node: &KdlNode) -> Result<BaseBindingOwned, Fault> {
    let mut words = Words::of(node)?;
    let source = track(&mut words)?;
    let first = words.property("channel").map(|channel| channel.whole().map(Index::new)).transpose()?;
    let order = turn_order(&mut words)?;
    let unit = unit(&mut words)?;
    let (direction, world) = seen_from(&mut words)?;
    let (fields, mounting) = base_block(node)?;
    let numbers = match (fields, first) {
        (Some(fields), None) => TurnNumbersOwned::Fields(fields),
        (None, Some(first)) => TurnNumbersOwned::ChannelsFrom(first),
        _ => return Err(words.fault("an orientation has either \"channel=\" or a block with its \"fields\"")),
    };
    let base = BaseBindingOwned { source, numbers, order, unit, direction, world, mounting };
    checked_base(words, base)
}

fn checked_base(words: Words<'_>, base: BaseBindingOwned) -> Result<BaseBindingOwned, Fault> {
    check_base(&base).map_err(|why| words.fault(why))?;
    words.finish(true)?;
    Ok(base)
}

fn turn_order(words: &mut Words<'_>) -> Result<TurnOrder, Fault> {
    let order = words.required("order")?;
    order_of(order.text()?).ok_or_else(|| order.fault("the order is wxyz, xyzw, or three axes such as fixed-xyz and moving-zyx"))
}

/// The direction of an orientation and its world. They are never guessed: each stands there, or the text is refused.
fn seen_from(words: &mut Words<'_>) -> Result<(TurnDirection, WorldUp), Fault> {
    let direction = words.required("direction")?.one_of(&DIRECTIONS)?;
    Ok((direction, words.required("world")?.one_of(&WORLDS)?))
}

/// The names of the fields that hold an orientation.
type Fields = MaxLen<Vec<FieldNameOwned>, TURN_NUMBERS_MAX>;

/// The fields and the mounting in the block of the base `node`.
fn base_block(node: &KdlNode) -> Result<(Option<Fields>, Option<Mounting>), Fault> {
    let (mut fields, mut mounting) = (None, None);
    for child in node.iter_children() {
        match child.name().value() {
            "fields" if fields.is_none() => fields = Some(self::fields(child)?),
            "mount" if mounting.is_none() => mounting = Some(mount(child)?),
            _ => return Err(unknown(child, "fields and mount, each once")),
        }
    }
    Ok((fields, mounting))
}

fn fields(node: &KdlNode) -> Result<Fields, Fault> {
    let mut words = Words::of(node)?;
    let mut fields = Vec::new();
    while let Some(word) = words.argument() {
        if fields.len() >= TURN_NUMBERS_MAX {
            return Err(word.fault(format!("there are at most {TURN_NUMBERS_MAX} fields")));
        }
        fields.push(FieldNameOwned(held(&word, word.text()?)?));
    }
    words.finish(false)?;
    MaxLen::new(fields).map_err(|_too_long| Fault::at(start_of(node), "too many fields"))
}

fn mount(node: &KdlNode) -> Result<Mounting, Fault> {
    let mut words = Words::of(node)?;
    let mut angle = |name| amount(&mut words, name).map(|angle| angle.unwrap_or(super::write::NO_ZERO));
    let mounting = Mounting { roll: angle("roll")?, pitch: angle("pitch")?, yaw: angle("yaw")? };
    words.finish(false)?;
    Ok(mounting)
}
