# sw_project_file

A project on disk: its file `<name>.wwt` and the folder `<name>.files/` beside it, found, measured and removed together
(PLAT-54).

- `files_dir`: the folder of files of a project file; `is_files_dir` tells one by its name.
- `is_free`: whether a project can be made at a path.
- `is_folder`: whether a project is kept as a folder of piece files, as 0.28 and earlier saved it.
- `bytes`: what a project takes on disk.
- `remove`: removes a project whole; `gone` counts a removal of what is not there as done.

Layer `domain`. `sw_capture` opens and writes the store in the file; this crate opens no project.
