# Robots

A pose set binds the joints of a robot file to tracks. The pose at a time comes from them, and the Robot view draws it.

1. Put the robot file into the project, its meshes beside it. URDF, MJCF and SDF are read.

```json
{"tool":"execute","arguments":{"path":"data.put_file","args":{"part":{"path":"files/models/arm/arm.urdf","at":"0 B","content":{"Text":"<robot name=\"arm\"><link name=\"foot\"/><link name=\"upper\"/><joint name=\"shoulder\" type=\"continuous\"><parent link=\"foot\"/><child link=\"upper\"/><axis xyz=\"0 0 1\"/></joint></robot>\n"},"is_last":true,"replace":false}}}}
```

2. Make a pose set, and list the joints.

```json
{"tool":"execute","arguments":{"path":"poses.make","args":{"name":"arm","robot":"files/models/arm/arm.urdf"}}}
```

```json
{"tool":"query","arguments":{"path":"poses.robot","args":{"name":"arm","from":1}}}
```

## Which track moves a joint

You know the track, its unit, sign, ratio and zero: go to step 4. Else find them from a move. Nothing here moves a motor. Ask the
person to switch the motors off, hold the joint still for a second, move it alone by about 90 degrees, hold it, and bring it back.
Record meanwhile (topic `record`).

3. `poses.find` reads the time of the move and proposes bindings. `by` is how far the value of the joint went, below 0 where it
   fell. `stood` is its value before the move. `still` is a time without a move; without it the noise comes from the move itself.
   Give `counts_per_turn` where the encoder is known. `known` is `About` by eye, `Exactly` for a measured angle.

```json
{"tool":"query","arguments":{"path":"poses.find","args":{"name":"arm","wanted":{"joint":"shoulder","moved":{"start":"0 s","end":"3600 s"},"still":null,"by":{"number":90.0,"unit":"Degree"},"known":"About","stood":{"number":0.0,"unit":"Degree"},"counts_per_turn":null}}}}
```

   - `proposals` empty: nothing moved with the joint. Say so; never bind a guess of your own.
   - Two or more: that many numbers moved. Name them and ask the person which one it is.
   - `sure` is `Sure`, `Likely` or `Guess`. `is_unit_guessed` and `are_counts_guessed` say what is not known, `other_ratios` which
     gears fit as well.
   - `others` changed too, and are no position of this joint: a speed, a counter, another unit.

4. `poses.bind` takes the `binding` of a proposal as it is. It is one step of undo. The value of the joint is
   sign x number x unit / ratio + zero.

```text
{"path":"poses.bind","args":{"name":"arm","binding":BINDING}}
```

In the window the same is the button "Find it by a move" at a joint of the Robot view, with a ghost of the proposal.

## The pose

5. `poses.pose` tells each joint at a time, or at the playhead without `at`. A joint without a value says why.

```json
{"tool":"query","arguments":{"path":"poses.pose","args":{"name":"arm","at":"10 s"}}}
```

   `poses.part` tells where a part is. `poses.text` and `poses.write` give and take the whole set as text.

## Forces, colours and a path

6. `poses.bind_arrow` shows one to three tracks as a force at a part, or one as a torque about the axis of a joint. The unit of the
   track holds; `unit` is for a track without one.

```json
{"tool":"execute","arguments":{"path":"poses.bind_arrow","args":{"name":"arm","arrow":{"place":{"Part":"upper"},"shows":"Force","lanes":[{"axis":"X","source":{"role":"arm","path":"fx"},"number":"Whole","sense":"With"}],"unit":"N"}}}}
```

   `poses.arrows` tells each value and both ends of its arrow, `poses.scale_arrows` sets how long 1 N and 1 Nm are.

7. `poses.bind_colour` colours parts by one quantity between two ends, `poses.colours` tells the values. `poses.bind_trace` sets a
   point of a part and a span, `poses.trace` tells its path. A missing value says why and is never 0.

8. The kind `robot` of `layouts.open_widget` shows it to the person, on the `Data` source `files/poses/NAME.kdl`.
