//! The conventions that the numbers of a track may follow, to be scored against what was measured (TL-386).

use eventfull_orientation::{
    About, AngleOrder, AngleUnit, Axis, AxisDirection, Direction, FormOwned, OrientationOwned, PartAtOwned, SourceOwned,
};

/// The ways to hand three numbers to the three angles of an order, as they stand first.
const WAYS: [[usize; 3]; 6] = [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]];
/// The orders of `AngleOrder::AXES` about three different axes: names tell roll, pitch and yaw, one about each.
const THREE_AXES: usize = 6;

/// A number of a track that may be a part of an orientation.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Part {
    /// Where it is read.
    pub(crate) source: SourceOwned,
    /// Its name; empty where nobody gave one.
    pub(crate) name: String,
}

/// The numbers of a track whose convention is looked for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Asked {
    /// Four of a quaternion, three angles or the nine of a matrix.
    pub(crate) parts: Vec<Part>,
    /// Whether their names tell which is which: they stand as w, x, y, z or as roll, pitch, yaw.
    pub(crate) is_named: bool,
    /// Whether the track tells the unit of its angles, and the numbers are given in radians.
    pub(crate) has_unit: bool,
}

/// A convention the numbers may follow.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Candidate {
    /// The convention, of a sensor that sits straight.
    pub(crate) of: OrientationOwned,
    /// Which of the numbers asked about each of its own is.
    pub(crate) picks: Vec<usize>,
    /// What it is in words.
    pub(crate) words: String,
}

/// Every convention that `asked` may follow, the usual one first: body to world, Z up.
pub(crate) fn candidates(asked: &Asked) -> Vec<Candidate> {
    let forms = match asked.parts.len() {
        4 => quaternions(asked),
        3 => angles(asked),
        9 => matrix(asked),
        _ => Vec::new(),
    };
    let mut all = Vec::with_capacity(forms.len().saturating_mul(4));
    for (form, picks) in forms {
        for up in [AxisDirection::PlusZ, AxisDirection::MinusZ] {
            for direction in [Direction::BodyToWorld, Direction::WorldToBody] {
                let of = OrientationOwned { direction, up, ..OrientationOwned::of(form.clone()) };
                let words = words(asked, (&of, &picks));
                all.push(Candidate { of, picks: picks.clone(), words });
            }
        }
    }
    all
}

/// The numbers of `asked` at `picks`.
fn sources<const N: usize>(asked: &Asked, picks: [usize; N]) -> Option<Vec<SourceOwned>> {
    picks.iter().map(|pick| asked.parts.get(*pick).map(|part| part.source.clone())).collect()
}

fn quaternions(asked: &Asked) -> Vec<(FormOwned, Vec<usize>)> {
    let first: &[[usize; 4]] = if asked.is_named {
        &[[0, 1, 2, 3]]
    } else {
        &[[0, 1, 2, 3], [3, 0, 1, 2]]
    };
    let form = |picks: &[usize; 4]| {
        let [w, x, y, z]: [SourceOwned; 4] = sources(asked, *picks)?.try_into().ok()?;
        Some((FormOwned::Quaternion { w, x, y, z }, picks.to_vec()))
    };
    first.iter().filter_map(form).collect()
}

fn matrix(asked: &Asked) -> Vec<(FormOwned, Vec<usize>)> {
    let picks = [0, 1, 2, 3, 4, 5, 6, 7, 8];
    let values = sources(asked, picks);
    values.map(|values| (FormOwned::Matrix { values }, picks.to_vec())).into_iter().collect()
}

/// Angles about fixed axes alone: the same about turning ones are those in the other order.
fn angles(asked: &Asked) -> Vec<(FormOwned, Vec<usize>)> {
    let units: &[Option<AngleUnit>] = if asked.has_unit {
        &[None]
    } else {
        &[Some(AngleUnit::Radians), Some(AngleUnit::Degrees)]
    };
    let mut all = Vec::new();
    for (axes, picks) in orders(asked.is_named) {
        let [first, second, third] = axes;
        for unit in units {
            let Some(values) = sources(asked, picks) else { continue };
            let about = About::Fixed;
            all.push((FormOwned::Angles { first, second, third, about, unit: *unit, values }, picks.to_vec()));
        }
    }
    all
}

/// The axes of each order of angles, and which number turns about each of them.
fn orders(is_named: bool) -> Vec<([Axis; 3], [usize; 3])> {
    if is_named {
        let own = |axis: Axis| match axis {
            Axis::Y => 1,
            Axis::Z => 2,
            Axis::X | Axis::Unknown(_) => 0,
        };
        return AngleOrder::AXES.iter().take(THREE_AXES).map(|axes| (*axes, axes.map(own))).collect();
    }
    AngleOrder::AXES.iter().flat_map(|axes| WAYS.map(|way| (*axes, way))).collect()
}

/// The convention `of` in words. Three angles are told with the number that turns about each axis, which its own words leave out.
fn words(asked: &Asked, (of, picks): (&OrientationOwned, &[usize])) -> String {
    let FormOwned::Angles { first, second, third, .. } = &of.form else {
        return of.words();
    };
    let said = [first, second, third].into_iter().zip(picks).filter_map(|(axis, pick)| {
        let part = asked.parts.get(*pick)?;
        Some(format!("{} about {}", name_of(part), axis.name()))
    });
    format!("{}: {}", of.words(), said.collect::<Vec<_>>().join(", "))
}

/// What a person knows the number `part` by.
fn name_of(part: &Part) -> String {
    match &part.source.at {
        _ if !part.name.is_empty() => part.name.clone(),
        PartAtOwned::Channel(channel) => format!("channel {channel}"),
        PartAtOwned::Field(path) => path.clone(),
        PartAtOwned::Unknown(_) => "a number".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(numbers: u32, (is_named, has_unit): (bool, bool)) -> Asked {
        let part = |channel| Part { source: SourceOwned::channel(channel), name: String::new() };
        Asked { parts: (0..numbers).map(part).collect(), is_named, has_unit }
    }

    #[test]
    fn the_usual_convention_comes_first_and_each_one_once() {
        for (numbers, flags, wanted) in [
            (4, (false, false), 8),
            (4, (true, false), 4),
            (9, (false, false), 4),
            (3, (true, true), 24),
            (3, (true, false), 48),
            (3, (false, false), 576),
            (5, (false, false), 0),
        ] {
            let all = candidates(&asked(numbers, flags));
            assert_eq!(all.len(), wanted, "{numbers} numbers, {flags:?}");
            let is_again = |(nth, one): (usize, &Candidate)| all.iter().take(nth).any(|other| other.of == one.of);
            assert!(!all.iter().enumerate().any(is_again), "{numbers} numbers, {flags:?}");
        }
        let all = candidates(&asked(4, (false, false)));
        let words: Vec<_> = all.iter().map(|one| one.words.as_str()).collect();
        assert_eq!(words.first(), Some(&"wxyz, body to world, Z up"));
        assert!(words.contains(&"xyzw, world to body, Z down"), "{words:?}");
    }

    #[test]
    fn three_angles_say_which_number_turns_about_which_axis() {
        let first = candidates(&asked(3, (false, false))).remove(0);
        assert_eq!(
            first.words,
            "angles XYZ about fixed axes in radians, body to world, Z up: channel 0 about X, channel 1 about Y, channel 2 about Z"
        );
        let mut named = asked(3, (true, true));
        for (part, name) in named.parts.iter_mut().zip(["roll", "pitch", "yaw"]) {
            part.name = name.to_owned();
        }
        let last = candidates(&named).pop().expect("some");
        assert!(last.words.ends_with("yaw about Z, pitch about Y, roll about X"), "{}", last.words);
    }
}
