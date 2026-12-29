# sw_imports

The imports of a session: a file opened once, looked at by its readers and taken into the project's tables as a job.

Layer `domain`. The commands `data.preview_import` and `data.import` call it, and the import windows of the app do. It
reaches the session through the trait `ImportHost`, and knows neither the process nor who may call. The file is never read
here: `sw_data::import` hands its bytes to a process of its own and gives checked rows back.

Many files (`Imports::pick_many`) are one list and one job. A file that fails keeps no other out, and all that were read are
listed in one step of undo, also after a stop.
