# sw_camera_api

Camera commands: the frame of a recorded camera at a time, the steps from frame to frame, the Camera view, and an agent's leave to see frames.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `camera`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size. A camera is a
track of compressed packets, one a frame, as eventfull stores them.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
