# sw_mesh

Meshes out of files that anyone may have written: STL, glTF and GLB, OBJ, 3MF, and COLLADA (DAE), read in plain Rust within limits.

A mesh is the surface of a solid as triangles. `read` takes the bytes of a file and gives a `Mesh`: the corners with their normals, the triangles, and the parts with their names and colours. It also has the unit and the axis that points up, where the file says them. `read_file` does the same for a file on the disk, together with the files that it names beside it.

## What each format says

| Format | Unit | Up axis | Colours |
|---|---|---|---|
| STL, binary and text | None | None | None |
| glTF 2.0 and GLB | Metre | Y | One for each material |
| OBJ with MTL | None | None | One for each material |
| 3MF | In the file, else millimetre | Z | One for each triangle |
| COLLADA (DAE) | In the file, else metre | In the file, else Y | One for each material |

An STL file of 84 by 20 by 5 may be 84 mm long or 84 m long. The crate does not choose: `Mesh::unit` is then `None`, and `Mesh::size_text` gives "84 x 20 x 5, no unit in the file". Once the unit and the up axis are known, `Mesh::in_metres` gives the mesh in metres with Z up.

`Mesh::notes` tells what the mesh does not show of its file, for example pictures on the surface, or triangles without an area.

## Limits

A file counts as untrusted. A damaged, cut, or oversized one gives a `MeshError`, and never a panic. A file states numbers about itself. Each is compared with the `Limits` and with the bytes that are really there before memory is taken for it.

- `file_max`: the bytes of the file with those it names
- `file_max` again: the bytes that the shared parts of a COLLADA file may be read anew
- `unpacked_max`: the bytes that a 3MF package unpacks to
- `triangles_max`, `vertices_max`, and `parts_max`: the triangles, corners, and parts
- `depth_max`: the depth of parts inside parts

A glTF or OBJ file may name other files. Only files in the folder given are read. A path with `..`, a path from the root, a network address, and a link out of the folder are refused with their name.

## Coarse copies

`Mesh::coarse` gives a copy of at most 5,000 triangles for small pictures. It lays a grid over the mesh and merges the corners in each cell. A mesh that is small enough stays as it is.

## Tests

The tests make their files in code, in `tests/it/made.rs`. The fuzz targets are `mesh_stl`, `mesh_gltf`, `mesh_obj`, `mesh_3mf`, and `mesh_dae` in the `fuzz` folder of the repository, and `tests/it/corpus.rs` replays their corpora.

Layer `foundation`.
