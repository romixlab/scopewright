# sw_log_ui

The device log view: lines with level and source, filters, jump to the timeline.

Layer `ui`. `panel` is the Log panel (LOG-1); `lines` draws the lines in it and `file` its firmware file. `shelf` opens,
finds and fetches that file off the thread that draws. `pick` asks the person for it: the system's dialog, or what the
app gives a page. `sources` holds where files are found without the person, for all windows: the app gives it, and a
window without it looks nowhere, so no test reads the host's folders.
