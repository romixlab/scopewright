//! From a pose set to its text.

use super::{DIRECTIONS, WORLDS, word_of};
use crate::bound::scale_of;
use crate::units::UNITS;
use crate::{Answer, unfit};
use std::fmt::Write as _;
use sw_api_types::{SourceRefOwned, is_hidden};
use sw_poses_api::{
    BaseBindingOwned, JointBindingOwned, JointScale, NumberPickOwned, POSE_TEXT_MAX, PoseAmount, PoseSetOwned, PoseUnit, Sense,
    SetpointOwned, TurnNumbersOwned,
};

/// The zero of a joint whose text gives none, and an angle a mounting does not name.
pub(super) const NO_ZERO: PoseAmount = PoseAmount { number: 0.0, unit: PoseUnit::Radian };

/// The text of `set`, one line for each joint.
///
/// # Errors
///
/// [sw_poses_api::PoseErrorOwned::BadBinding] for a set with something of a later version, or one longer than a text may be.
pub fn write(set: &PoseSetOwned) -> Answer<String> {
    let mut text = format!("pose-set model={} {{\n", quoted(set.robot.0.as_str()));
    let written = set.base.as_ref().map_or(Some(()), |base| base_line(&mut text, base));
    let written = written.and_then(|()| set.joints.iter().try_for_each(|joint| joint_line(&mut text, joint)));
    let written = written.and_then(|()| ghost_block(&mut text, &set.setpoints));
    let written = written.and_then(|()| super::shown::write(&mut text, set));
    written.ok_or_else(|| unfit("it holds something of a later version"))?;
    text.push_str("}\n");
    if text.len() > POSE_TEXT_MAX {
        return Err(unfit("the text of the pose set would be longer than 64 KiB"));
    }
    Ok(text)
}

/// Adds ` name=value` to `text`.
pub(super) fn add(text: &mut String, name: &str, value: &str) {
    text.push(' ');
    text.push_str(name);
    text.push('=');
    text.push_str(value);
}

/// Adds the line of `joint`; `None` where it holds something of a later version.
fn joint_line(text: &mut String, joint: &JointBindingOwned) -> Option<()> {
    text.push_str("    ");
    add_named(text, (joint.joint.as_str(), &joint.source, &joint.number))?;
    let scale = scale_of(joint);
    add_scale(text, &scale, scale.ratio != 1.0)?;
    text.push('\n');
    Some(())
}

/// Adds the block of `setpoints`, where there are any.
fn ghost_block(text: &mut String, setpoints: &[SetpointOwned]) -> Option<()> {
    if setpoints.is_empty() {
        return Some(());
    }
    text.push_str("    ghost setpoint {\n");
    for setpoint in setpoints {
        text.push_str("        ");
        add_named(text, (setpoint.joint.as_str(), &setpoint.source, &setpoint.number))?;
        if let Some(scale) = &setpoint.scale {
            // the ratio always stands there: a line that says nothing of it is scaled as the measured joint
            add_scale(text, scale, true)?;
        }
        text.push('\n');
    }
    text.push_str("    }\n");
    Some(())
}

/// Adds the name of a joint and the number of the track that moves it.
fn add_named(text: &mut String, (joint, source, pick): (&str, &SourceRefOwned, &NumberPickOwned)) -> Option<()> {
    text.push_str("joint ");
    text.push_str(&quoted(joint));
    add(text, "track", &track(source.role.0.as_str(), source.path.as_str()));
    add_number(text, pick)
}

/// Adds how a number becomes the value of its joint, its ratio where `says_ratio`.
fn add_scale(text: &mut String, scale: &JointScale, says_ratio: bool) -> Option<()> {
    if let Some(unit) = scale.unit {
        add(text, "unit", word(&UNITS, unit)?);
    }
    if let Some(counts) = scale.counts_per_turn {
        add(text, "counts-per-turn", &counts.get().to_string());
    }
    if says_ratio {
        add(text, "ratio", &number(scale.ratio));
    }
    match scale.sense {
        Sense::With => {}
        Sense::Against => add(text, "sign", "-1"),
        Sense::Unknown(_) => return None,
    }
    if scale.zero != NO_ZERO {
        add(text, "zero", &amount(scale.zero)?);
    }
    Some(())
}

/// Adds which number of its track moves a joint.
pub(super) fn add_number(text: &mut String, pick: &NumberPickOwned) -> Option<()> {
    match pick {
        NumberPickOwned::Whole => {}
        NumberPickOwned::Field(name) => add(text, "field", &quoted(name.as_str())),
        NumberPickOwned::Channel(channel) => add(text, "channel", &channel.get().to_string()),
        NumberPickOwned::Unknown(_) => return None,
    }
    Some(())
}

/// Adds the lines of `base`; `None` where it holds something of a later version.
fn base_line(text: &mut String, base: &BaseBindingOwned) -> Option<()> {
    text.push_str("    base");
    add(text, "track", &track(base.source.role.0.as_str(), base.source.path.as_str()));
    if let TurnNumbersOwned::ChannelsFrom(first) = &base.numbers {
        add(text, "channel", &first.get().to_string());
    }
    add(text, "order", &word_of(base.order)?);
    if let Some(unit) = base.unit {
        add(text, "unit", word(&UNITS, unit)?);
    }
    add(text, "direction", word(&DIRECTIONS, base.direction)?);
    add(text, "world", word(&WORLDS, base.world)?);
    base_block(text, base)
}

/// Ends the line of `base` with the block of its fields and its mounting, where it has either.
fn base_block(text: &mut String, base: &BaseBindingOwned) -> Option<()> {
    let fields = match &base.numbers {
        TurnNumbersOwned::Fields(fields) => Some(fields),
        TurnNumbersOwned::ChannelsFrom(_) => None,
        TurnNumbersOwned::Unknown(_) => return None,
    };
    if fields.is_none() && base.mounting.is_none() {
        text.push('\n');
        return Some(());
    }
    text.push_str(" {\n");
    if let Some(fields) = fields {
        text.push_str("        fields");
        for field in fields.iter() {
            text.push(' ');
            text.push_str(&quoted(field.0.as_str()));
        }
        text.push('\n');
    }
    if let Some(mounting) = base.mounting {
        text.push_str("        mount");
        for (name, angle) in [("roll", mounting.roll), ("pitch", mounting.pitch), ("yaw", mounting.yaw)] {
            add(text, name, &amount(angle)?);
        }
        text.push('\n');
    }
    text.push_str("    }\n");
    Some(())
}

pub(super) fn track(role: &str, path: &str) -> String {
    quoted(&format!("{role}/{path}"))
}

/// The word for `meaning` among `words`.
pub(super) fn word<'w, T: PartialEq>(words: &[(&'w str, T)], meaning: T) -> Option<&'w str> {
    words.iter().find(|(_, own)| *own == meaning).map(|(word, _)| *word)
}

fn amount(amount: PoseAmount) -> Option<String> {
    Some(format!("({}){}", word(&UNITS, amount.unit)?, number(amount.number)))
}

/// The shortest digits that read back as `number`.
pub(super) fn number(number: f64) -> String {
    format!("{number:?}")
}

/// `text` as a KDL string. What shows nothing or turns the direction of the text is written by its number, so that a text reads
/// as what it is.
pub(super) fn quoted(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len().saturating_add(2));
    quoted.push('"');
    for letter in text.chars() {
        match letter {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            '\n' => quoted.push_str("\\n"),
            '\t' => quoted.push_str("\\t"),
            _ if letter.is_control() || is_hidden(letter) => write!(quoted, "\\u{{{:x}}}", u32::from(letter)).expect("a String takes all"),
            _ => quoted.push(letter),
        }
    }
    quoted.push('"');
    quoted
}
