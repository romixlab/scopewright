# sw_picture_api

Picture commands: the tiles on screen, and pictures of a lane, a robot, a tile, a window and an area the person
drew, each told in text.

Layer `contracts`. One area of the command API, a `#[ww_trait]` that `sw_api`'s `ScopewrightApi` mounts as `picture`.
Each command carries its effect, takes and returns wire_weaver types only, and answers in bounded size: a picture has a
most of bytes and pixels, every list and text a named `_MAX`. The app reads back its own frame; `sw_commands` serves the
area and decides who may see what.

`no_std` with `alloc`; the `std` feature adds the owned forms of the types.
