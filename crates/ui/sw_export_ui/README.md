# sw_export_ui

The export window: what is exported, the span, the format, its settings, a preview of the first rows, and the file.

Layer `ui`. A view that offers an export holds an `ExportWindow`, made from an `ExportRequest`, and shows it each frame
until it says it is closed. It names every file that is there already before one is written over. Every step is a `session.exports` command, so an agent does the same without the window.
`copy` gives the same table as text for the clipboard.
