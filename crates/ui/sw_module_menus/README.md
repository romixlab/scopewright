# sw_module_menus

The entries that modules put into the app's menus, as the menus show them (DATA-25). `sw_module_entries` makes the list, which
the command `data.module_entries` answers too; this crate draws it, tells what
was chosen and follows the calls of modules.

- `offered_on_lane` and `offered_on_selection`: the entries in the menu of a lane and of a selection. An entry of a decoder has
  the id of the app's own entry under Analyse, so a click takes the same way. `lane_export` and `span_export` read the id of an
  entry that opens the export window with a format chosen.
- `rows_ui` and `Row`: the entries in a menu of a table or a device.
- `lane_call` and `span_call`: the call that an entry of a lane or of a selection stands for (DATA-26). `ask_call`, `tell_call` and
  `take_calls` bring a chosen one from the menu to its window.
- `ModuleCalls`: the calls of a window from the click to the toast, with the one dialog that asks the person before a call.
- `in_menu_bar` and `chosen_in_menu_bar`: the menu Tools, Modules.

Each entry stands under the name of its module with the id of the module beside it. One that is off says why.

Layer `ui`. It builds on `sw_module_entries`, `sw_commands`, `sw_jobs` and the menus of eventfull and vhrd_egui.
