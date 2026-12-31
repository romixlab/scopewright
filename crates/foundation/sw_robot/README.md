# sw_robot

The tree of a robot: its parts, joints, limits and shapes, and the place of every part from the values of the joints.

```rust
use sw_robot::{FilePath, MemoryFolder, read};

let file = FilePath::new("arm.urdf").expect("a path within the folder");
let mut folder = MemoryFolder::new(None);
folder.put(file.clone(), br#"<robot name="arm"><link name="foot"/></robot>"#.to_vec());
let reading = read(&folder, &file).expect("a robot");
assert_eq!(reading.robot.parts().len(), 1);
assert!(reading.notes.list.is_empty());
```

- `read` reads URDF, MJCF, the format of MuJoCo, and SDF, the format of Gazebo. `Notes` list what of a file is not in the robot, each with its line.
- An SDF file may hold several models. `read` takes the first and names the others in the notes; `read_model` takes one by its name.
- `Builder` takes parts and joints in any order and makes a `Robot`, or says why they are no tree.
- `Robot::pose` takes the values of the joints and gives the place of every part. A value beyond a limit is kept and marked. A joint without a value is told, and what hangs on it is marked as unknown; it is never taken for 0.
- A joint may follow another one, by a factor and an offset.
- A joint of SDF with two axes, and a screw, are two joints here with a part without a name between them. The second is called `NAME::axis2` or `NAME::slide`. What is in a model within the model is called `MODEL::NAME`.
- Links of SDF that hang on nothing hang on a part `world`: by a free joint, or by a fixed one where the model is static. A model with one such link has that link as its root, as in URDF.
- Lengths are metres and angles are radians, in the types of `exact_units`.

## What it guards against

A robot file may come from anyone, so everything in it has a limit: bytes, files, elements, parts, shapes, depth and the size of numbers. A document type is refused, and so are parts that hang on each other in a ring.

All files are looked for in one `Folder`. A path with `..`, an absolute path and a link that leads out of the folder are refused, with the name of the file. `package://` and `model://` mean that folder too, and an SDF file includes models by `model://` alone. A file with xacro in it is refused, because xacro would have to be run. So is a file with something that is not read and without which the robot would be another one, such as a gearbox of SDF or a `<replicate>` of MJCF.

## What it leaves to others

The crate draws nothing and opens no mesh: a shape names the file of its mesh, a scale and a place.

Layer `foundation`.
