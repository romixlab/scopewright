# sw_entries

The entries of a project as its commands tell them: listed by path, searched and sorted, each with its size and its state.

Layer `domain`. The command `data.list` answers with it. It keeps an index of the descriptions and the files at the project's paths and
follows the store's changes, so a list reads no row of a table and decodes no description twice. The run of an entry is
opened for an entry that a page shows, and once more only while it is being written.
