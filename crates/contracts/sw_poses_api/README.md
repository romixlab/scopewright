# sw_poses_api

Pose set commands: which track moves which joint of a robot kept in the project, and the pose at a time.
A second pose, of the setpoints or of another recording, tells how far each joint is off.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `poses`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
