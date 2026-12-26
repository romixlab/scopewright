# sw_describers

The describers of every item type the app knows (AI-20), for whoever reads a project: the app, an agent, a program.

`describers()` gives them all: what each area registers, and those that the crates of device functions and scripts
register themselves. The session's commands and the Python package read items through the same list, so an item is
told the same way everywhere.

Layer `domain`. A crate with an item type of its own implements `Describe` and is added here.
