# sw_session_ui

The session's tabs, its size, saving and recovery, and the dialogs that open files.

Layer `ui`. `ProjectTabs` draws a tab per open session, `Keeper` the session's size and place with Save, Save as and
the question before a close, `Files` the dialogs and drops that open a file, `Projects` the recent projects, and
`Recoverer` the untitled projects left by an earlier quit or crash. Each change is a command sent through the gate as the
person at the window.
