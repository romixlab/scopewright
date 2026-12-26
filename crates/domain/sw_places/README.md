# sw_places

The places of data outside a project: what this PC keeps for every project, the folders and projects attached, and copies
to and from a project.

Layer `domain`. The commands `data.places`, `attach`, `detach`, `keep_on_pc`, `take_from_pc`, `rename_on_pc` and
`remove_on_pc` call it, and `data.list`,
`describe`, `rows`, `cells` and `read_file` do for an entry that lies outside the project.

What this PC keeps lies in the folder `library` of the app:

| Path of the entry | File |
|---|---|
| `scripts/<name>` | `scripts/<name>.rhai` |
| `files/<path>` | `files/<path>` |
| `files/i2c/<bus>.json` | `i2c/<bus>.json`, the saved lists of I2C transactions; only read here |
| `data/<path>` | `data/<path>.wwt`, a project file with this one table or grid |

`attached.json` beside them names what is attached. A place attached is only read.

A copy is a copy: nothing leads back to where it came from. It appears whole or not at all, and never takes the place of
something else without being told to. A rename never does, and what is removed is gone for good. Who may call, and what a caller may see of the paths of this PC, is checked before
anything here is called. The crate is empty in the browser, which has no files.
