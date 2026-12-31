# sw_app_testkit

The app's command API on a socket in a folder of its own, without a window, for the tests of programs that connect to it (SCR-3).

Layer `tests`. `App::start` is the server the app runs, over a session of its own; `App::tracks` reads back what a program put
on the timeline. The program does the same for the Python tests: it listens where a program looks by default, prints `ready`, and
answers each line of its input with one line of JSON:

- `tracks`: every track with its name, kind, unit, items and numbers.
- `actors`: the names of everybody in the session.
- `ask`: from now on the person is asked before an edit, and nobody answers.

It ends with its input.
