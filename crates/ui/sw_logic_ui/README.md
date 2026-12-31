# sw_logic_ui

The logic analyzer panel: channels, rate, depth, trigger, and the state of the capture (LA-3).

Layer `ui`. `LogicPanel` shows one analyzer of a device: its channels by their names with a condition of the trigger for
each, the rates that fit the number of ticked channels, the depth and how long it lasts, and the capture under way.
`LogicWidget` puts it in a tab, opened from the device view as the view of `ww_logic_analyzer::LogicAnalyzer`, and keeps
the settings with the tab.

The panel asks `session.logic` and `session.jobs`, never the device. The tests drive it over the command API with the
fake probe of `sw_fake_logic`.
