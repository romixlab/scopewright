---
id: FILE-29
title: Meshes from files
status: wip
summary: Read STL, glTF, OBJ, 3MF and COLLADA files of solids, with their parts, colours, unit and size.
code:
  - crates/foundation/sw_mesh
tests:
  - crates/foundation/sw_mesh/tests/it
related: [FILE-1, FILE-26, FILE-32]
agents:
  inside: a library, whose meshes the Robot view (FILE-32) draws
---

`sw_mesh` reads the surface of a solid from STL (binary and text), glTF and GLB, OBJ with its materials, 3MF, and
COLLADA (DAE).

- STL and OBJ have no unit and no up axis. The mesh then says so and gives its size in plain numbers; nothing is guessed.
  glTF is in metres with Y up. 3MF has the unit of the file and Z up.
  COLLADA has the unit and the up axis of the file. Of COLLADA only triangles, polygons, places and plain colours are
  read; bones and movements are noted.
- What the mesh does not show of its file is noted: pictures, colours finer than a triangle, movements, points and lines,
  triangles without an area.
- Files count as untrusted. The limits are the size of the file, the unpacked size, triangles, corners, parts and depth.
  A broken file is refused with a typed error.
- A file may name others only inside of its own folder.
- A coarse copy of at most 5,000 triangles serves small pictures.
- The fuzz targets are `mesh_stl`, `mesh_gltf`, `mesh_obj`, `mesh_3mf` and `mesh_dae`.

The Robot view (FILE-32) draws a mesh as a robot of one part. Its import window asks for the unit and the up axis.
