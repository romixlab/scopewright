# sw_panel_testkit

Portwright's mock in a session and a panel opened on it by its kind, for the tests of the device panels.

Layer `tests`. `Bench` is an app's session with Portwright's mock connected under the role `portwright0`; `Bench::open` opens a
device panel on it by its widget kind, `until` steps frames until the window shows what a test waits for, and `shows`
looks for a text in it.
