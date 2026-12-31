# sw_robot

The tree of a robot: its parts, joints, limits and shapes, and the place of every part from the values of the joints.

- `Builder` takes parts and joints in any order and makes a `Robot`, or says why they are no tree.
- `Robot::pose` takes the values of the joints and gives the place of every part. A value beyond a limit is kept and marked. A joint without a value is told, and what hangs on it is marked as unknown; it is never taken for 0.
- A joint may follow another one, by a factor and an offset.
- Lengths are metres and angles are radians, in the types of `exact_units`.

The crate draws nothing and opens no mesh: a shape names the file of its mesh, a scale and a place.

Layer `foundation`.
