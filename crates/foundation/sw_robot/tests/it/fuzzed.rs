//! Any bytes as a robot, for the fuzz targets and the replay of their corpora.

use sw_robot::{FilePath, Folder, Form, Kind, MemoryFolder, Placed, Position, Radians, Robot, Turn, read};
use sw_robot::{Joint, JointValue, Metres};

/// Reads bytes as a robot file and, after each byte 0, another file of the folder: `1.xml`, `2.xml` and so on.
///
/// Each of them is there a second time as a model that SDF includes: `m1/model.sdf` is `model://m1`.
///
/// # Panics
///
/// When the robot has a number or a place that is none, or a mesh outside the folder: what the fuzzer looks for.
pub fn check(data: &[u8]) -> Option<Robot> {
    let path = |text: &str| FilePath::new(text).expect("a plain path");
    let mut folder = MemoryFolder::new(Some("robot".to_owned()));
    folder.put(path("meshes/a.stl"), Vec::new());
    for (number, file) in data.split(|byte| *byte == 0).enumerate() {
        folder.put(path(&format!("{number}.xml")), file.to_vec());
        folder.put(path(&format!("m{number}/model.sdf")), file.to_vec());
    }
    let reading = match read(&folder, &path("0.xml")) {
        Ok(reading) => reading,
        Err(error) => {
            // it repeats two names at most, each cut to 120 characters of up to ten bytes
            assert!(error.to_string().len() < 3_000, "an error as long as a file");
            return None;
        }
    };
    let robot = reading.robot;
    for form in robot.parts().iter().flat_map(|part| &part.shapes).map(|shape| &shape.form) {
        let Form::Mesh { path, scale } = form else { continue };
        assert!(folder.check(path).is_ok(), "a mesh that the folder has not: {path}");
        assert!(scale.iter().all(|scale| scale.is_finite()), "a mesh of no size");
    }
    let values: Vec<_> = (0..)
        .zip(robot.joints())
        .filter_map(|(at, joint)| Some((sw_robot::JointIndex::new(at), value(joint)?)))
        .collect();
    for values in [&values[..], &[]] {
        let pose = robot.pose(values).expect("values that fit");
        assert_eq!((pose.parts().len(), pose.joints().len()), (robot.parts().len(), robot.joints().len()));
        for placed in pose.parts() {
            let (Placed::Known(place) | Placed::Unknown { drawn: place, .. }) = placed;
            assert!(is_point(place.at), "a part at no place: {place:?}");
            let length: f64 = place.turn.wxyz().iter().map(|part| part * part).sum();
            assert!((length - 1.0).abs() < 1e-6, "a turn that is none: {place:?}");
        }
    }
    Some(robot)
}

fn is_point(at: Position) -> bool {
    [at.x, at.y, at.z].iter().all(|length| length.get().is_finite())
}

/// A value for the joint; none where it does not move.
fn value(joint: &Joint) -> Option<JointValue> {
    Some(match joint.kind {
        Kind::Fixed => return None,
        Kind::Turning { .. } | Kind::Continuous { .. } => JointValue::Angle(Radians::bounded(0.7)),
        Kind::Sliding { .. } => JointValue::Length(Metres::bounded(-0.3)),
        Kind::Ball { .. } => JointValue::Turn(Turn::from_wxyz([0.5, -0.5, 0.1, 0.0])?),
        Kind::Free => joint.rest.unwrap_or(JointValue::Place(sw_robot::Place::default())),
    })
}
