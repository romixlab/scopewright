# sw_models_ui

The models of tracks that say an orientation (TL-385): a mesh file of the project that stands in for the built-in body.

Layer `ui`, builds for wasm32. `of_file` gives the model of a mesh file. It reads the file off the window's thread, once for all
windows, and again when the project has another version of it. `ModelLanes` wraps what draws a timeline's lanes and gives each
track's model to it by the track's id, so that two tracks of one label can have two models and a lane and the large view show the same one. `drawn` turns a mesh that was read into one that is
drawn; the Robot view uses it too.

Which file a track has is a setting of the project, in `sw_data::track_settings`.
