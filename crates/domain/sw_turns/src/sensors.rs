//! The accelerometer and the gyroscope beside an orientation, found by the names and the units of the numbers (TL-386).

use eventfull_orientation::SourceOwned;
use eventfull_view::icons::OrientationPart;

/// Units of an acceleration, in lower case.
const ACCELERATIONS: [&str; 8] = ["m/s\u{b2}", "m/s^2", "m/s2", "m\u{b7}s\u{207b}\u{b2}", "g", "mg", "g\u{2099}", "gn"];
/// Units of a turning rate, in lower case.
const RATES: [&str; 6] = ["rad/s", "mrad/s", "\u{b0}/s", "deg/s", "dps", "mdps"];
/// What stands between the parts of a name.
const BETWEEN: [char; 5] = ['.', '_', '-', ' ', '/'];
/// Part of the name of an accelerometer and of a gyroscope.
const ACCELEROMETER: &str = "acc";
const GYROSCOPE: &str = "gyr";
/// Part of the name of an acceleration that has gravity taken off: it does not say which way is up.
const WITHOUT_GRAVITY: &str = "lin";

/// A sensor that tells three numbers, about X, Y and Z.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensor {
    /// What is up, while it rests.
    Accelerometer,
    /// How fast it turns.
    Gyroscope,
}

impl Sensor {
    /// What a person calls it.
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Accelerometer => "accelerometer",
            Self::Gyroscope => "gyroscope",
        }
    }

    /// Whether `word`, a name in lower case, is one of it.
    fn is_named(self, word: &str) -> bool {
        match self {
            Self::Accelerometer => word.contains(ACCELEROMETER) && !word.contains("angular"),
            Self::Gyroscope => word.contains(GYROSCOPE) || word.contains("angular_vel"),
        }
    }

    /// Whether `unit` is one of its numbers.
    fn is_told_in(self, unit: &str) -> bool {
        let unit = unit.to_lowercase();
        match self {
            Self::Accelerometer => ACCELERATIONS.contains(&unit.as_str()),
            Self::Gyroscope => RATES.contains(&unit.as_str()),
        }
    }
}

/// The numbers about X, Y and Z of `sensor` among `parts`, those of a track labelled `label` whose numbers all have the unit `unit`,
/// empty where they have none or several. `None` where the track has no such sensor.
pub(crate) fn axes_of(sensor: Sensor, (label, unit): (&str, &str), parts: &[OrientationPart]) -> Option<[SourceOwned; 3]> {
    let label = label.to_lowercase();
    let named: Vec<(usize, String, &SourceOwned)> = parts.iter().filter_map(|part| named(part, &label)).collect();
    if let [one, two, three] = parts
        && named.is_empty()
    {
        let is_it = sensor.is_named(&label) || sensor.is_told_in(unit);
        return is_it.then(|| [one, two, three].map(|part| part.part.source.clone()));
    }
    let of = |word: &str| {
        let axis = |wanted: usize| named.iter().find(|(axis, own, _)| *axis == wanted && own == word);
        let [x, y, z] = [0, 1, 2].map(|wanted| axis(wanted).map(|(.., source)| (*source).clone()));
        Some([x?, y?, z?])
    };
    let is_it = |word: &str| sensor.is_named(word) || (parts.len() == 3 && sensor.is_told_in(unit));
    let words: Vec<&str> = named.iter().map(|(_, word, _)| word.as_str()).filter(|word| is_it(word)).collect();
    let (whole, without): (Vec<&str>, Vec<&str>) = words.into_iter().partition(|word| !is_without_gravity(word));
    whole.into_iter().chain(without).find_map(of)
}

/// Whether what is called `name` is an acceleration with gravity taken off.
pub(crate) fn is_without_gravity(name: &str) -> bool {
    name.to_lowercase().contains(WITHOUT_GRAVITY)
}

/// The three numbers of a track that a person named as a sensor, whatever they are called.
pub(crate) fn any_three(parts: &[OrientationPart]) -> Option<[SourceOwned; 3]> {
    let [one, two, three] = parts else { return None };
    Some([one, two, three].map(|part| part.part.source.clone()))
}

/// The axis that the name of `part` ends with, 0 for X, and what stands before it: `accel` of `accel.x`, the `label` of its track
/// where the name is the axis alone.
fn named<'p>(part: &'p OrientationPart, label: &str) -> Option<(usize, String, &'p SourceOwned)> {
    let name = part.part.name.to_lowercase();
    let ends = [(0, "x"), (1, "y"), (2, "z")];
    let (axis, word) = ends.into_iter().find_map(|(axis, end)| Some((axis, name.strip_suffix(end)?)))?;
    let word = word.trim_end_matches(BETWEEN);
    // the letters of `ax` and `gx`; a label that ends so means something else
    let word = match word.rsplit(BETWEEN).next() {
        Some("") | None => label.to_owned(),
        Some("a") => format!("{word} {ACCELEROMETER}"),
        Some("g" | "w" | "omega") => format!("{word} {GYROSCOPE}"),
        Some(_) => word.to_owned(),
    };
    Some((axis, word, &part.part.source))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_orientation::NamedPart;

    fn parts(names: &[&str]) -> Vec<OrientationPart> {
        let part = |(channel, name): (u32, &&str)| OrientationPart {
            part: NamedPart {
                name: (*name).to_owned(),
                source: SourceOwned::channel(channel),
                is_angle: false,
            },
            radians: None,
        };
        (0..).zip(names).map(part).collect()
    }

    fn found(sensor: Sensor, of: (&str, &str), names: &[&str]) -> Option<[SourceOwned; 3]> {
        axes_of(sensor, of, &parts(names))
    }

    fn channels(of: [u32; 3]) -> Option<[SourceOwned; 3]> {
        Some(of.map(SourceOwned::channel))
    }

    #[test]
    fn the_names_and_the_units_people_give_are_understood() {
        use Sensor::{Accelerometer, Gyroscope};
        let all = ["qw", "qx", "qy", "qz", "ax", "ay", "az", "gx", "gy", "gz"];
        assert_eq!(found(Accelerometer, ("imu", ""), &all), channels([4, 5, 6]));
        assert_eq!(found(Gyroscope, ("imu", ""), &all), channels([7, 8, 9]));
        let fields = ["gyro.x", "gyro.y", "gyro.z", "accel.z", "accel.y", "accel.x"];
        assert_eq!(found(Accelerometer, ("imu", ""), &fields), channels([5, 4, 3]));
        assert_eq!(found(Gyroscope, ("imu", ""), &fields), channels([0, 1, 2]));
        for (label, unit) in [("imu.accelerometer", ""), ("imu.raw", "m/s\u{b2}"), ("Acc", "")] {
            assert_eq!(found(Accelerometer, (label, unit), &["", "", ""]), channels([0, 1, 2]), "{label} {unit}");
            assert_eq!(found(Accelerometer, (label, unit), &["x", "y", "z"]), channels([0, 1, 2]), "{label} {unit}");
            assert_eq!(found(Gyroscope, (label, unit), &["x", "y", "z"]), None, "{label} {unit}");
        }
        assert_eq!(found(Gyroscope, ("imu.raw", "\u{b0}/s"), &["", "", ""]), channels([0, 1, 2]));
    }

    #[test]
    fn the_acceleration_with_gravity_goes_before_the_one_without() {
        let both = ["lin_acc_x", "lin_acc_y", "lin_acc_z", "acc_x", "acc_y", "acc_z"];
        assert_eq!(found(Sensor::Accelerometer, ("imu", ""), &both), channels([3, 4, 5]));
    }

    #[test]
    fn what_is_neither_is_not_taken() {
        assert_eq!(found(Sensor::Accelerometer, ("arm_a", ""), &["x", "y", "z"]), None, "where an arm is");
        for names in [&["mx", "my", "mz"][..], &["w", "x", "y", "z"], &["ax", "ay"], &[]] {
            assert_eq!(found(Sensor::Accelerometer, ("imu", ""), names), None, "{names:?}");
            assert_eq!(found(Sensor::Gyroscope, ("imu", ""), names), None, "{names:?}");
        }
    }
}
