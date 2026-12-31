# sw_camera_api

Camera commands: the frame of a recorded camera at a time, the steps from frame to frame, the Camera view, an agent's leave to see frames,
and the cameras of the PC: how each stands, its preview and its set-up.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `camera`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size. A camera is a
track of compressed packets, one a frame, as eventfull stores them.

`ask_offers` and `preview` open a camera, and so does `capture.record` with its source. Everybody but a person asks for each
opening (CAM-4). `is_camera` tells the source of a camera from any other.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
