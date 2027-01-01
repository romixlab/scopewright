# sw_linked_ui

What the views of a project's tracks share, the timeline among them.

Layer `ui`. `view_context` is one context per session clock, so a selection, a hover or a highlight in one view shows in
the others, in every window; `draws` wakes the windows that show less than what is shared. `frequency` shares the
frequency under the pointer between spectra and spectrogram lanes.

`Bound` is the track a view keeps in a saved layout. `Follow` finds the project of that track again as projects open, close
and are saved, and says what is missing; `missing_ui` shows it with Remove. `Growth` wakes a view while a run is written.

`ages` says how long ago something was, in words.

`exported` is what a view offers the export window: its tracks, the spans of the timeline and the lanes of the project.
