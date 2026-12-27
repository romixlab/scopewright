# sw_export_ui

The export window: what is exported, the span, the format, its settings, a preview of the file, and where it goes.

Layer `ui`. A view that offers an export opens an `ExportRequest` in its `ExportWindows` and shows them each frame.
The window names every file that is there already before one is written over. Every step is a `session.exports` command, so an agent does the same without the window. A picture is drawn by
the view itself, off screen, through `DrawsPicture`; `Photo` draws one without a window, for `picture.take`.
`copy` gives the same table as text for the clipboard.
