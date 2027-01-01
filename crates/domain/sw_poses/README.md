# sw_poses

Pose sets: which track moves which joint of a robot, and how the robot stands at a time (FILE-31).

Layer `domain`, builds for wasm32. A pose set is a KDL text in the project, `files/poses/NAME.kdl`. It names a robot file of
the project and binds its joints and its base to numbers of tracks.

- `kept` lists, reads, writes and removes the pose sets of a project. Each change is one entry, which one undo takes back.
- `text` reads and writes the text. It may come from anyone, so its length, joints and depth are limited, and a word it does
  not know is an error with its line and column.
- `bound` checks and changes the bindings.
- `robot` reads the robot file, which may name only files of its own folder: `files/models/NAME` for an imported one.
- `meshes` reads the meshes a robot names, out of the same folder.
- `import` looks at a robot or a mesh of this computer: its parts, joints, triangles, unit, up axis and what is left out. It
  never writes to that folder, and gives the files that the project takes in.
- `moment` gives the pose at a time: `sign x number x unit / ratio + zero` for each joint, its age, how well its clock is
  known, and why a joint has no value. It never tells 0 for a value that is not there.
- `find` works out which number moves a joint, with sign, ratio, zero and how sure that is, from the numbers over a move there
  and back (FILE-33). It is pure: it takes the numbers and reads nothing itself.
- `ghost` gives a second pose beside the measured one, the setpoints or another recording at the same time after its start, and
  how far each joint is off (FILE-35).
- `worst` searches a range for the largest error, with a limit of samples and a flag that stops it.

```kdl
pose-set model="files/models/arm/arm.urdf" {
    base track="arm/imu.attitude" order=wxyz direction=body-to-world world=z-up {
        fields "q.w" "q.x" "q.y" "q.z"
    }
    joint "shoulder" track="arm/motor1.position" unit=rev ratio=9.0 sign=-1 zero=(deg)12.4
    joint "elbow" track="arm/motor2.state" field="msg.angle"
    ghost setpoint {
        joint "elbow" track="arm/motor2.command" field="msg.angle"
    }
}
```

A track is the role of its device, `/`, and its path there. `channel=0` is the first of a series. Without `unit` the number
counts in the unit its track tells.

Reading a pose reads the tracks, so it may wait for the disk: a window calls it off its thread. Feature `test-support` gives a
made-up arm for tests.
