---
id: DEV-43
title: Panels made in the window
status: testing
summary: A person makes a panel file from the items of a device, and adds and removes its parts, without writing a text.
related: [DEV-41, DEV-42, TL-383]
code:
  - crates/domain/sw_panel_files/src/add.rs
  - crates/domain/sw_panel_files/src/remove.rs
  - crates/domain/sw_panel_files/src/room.rs
  - crates/domain/sw_panel_files/src/offer.rs
  - crates/domain/sw_panel_files/src/make.rs
  - crates/domain/sw_panel_files/src/step.rs
  - crates/ui/sw_fields_ui/src/item.rs
  - crates/ui/sw_panels/src/made.rs
  - crates/ui/sw_panel_files_ui/src/hands.rs
  - crates/ui/sw_panel_files_ui/src/nest.rs
  - crates/ui/sw_panel_files_ui/src/palette.rs
  - crates/ui/sw_panel_files_ui/src/stock.rs
  - crates/ui/sw_tree_ui/src/maker.rs
tests:
  - crates/ui/sw_panel_files_ui/tests/it/adding.rs
  - crates/ui/sw_panel_files_ui/tests/it/dropping.rs
  - crates/ui/sw_panel_files_ui/tests/it/nesting.rs
  - crates/ui/sw_tree_ui/tests/it/making.rs
  - crates/ui/sw_tree_ui/tests/it/fields.rs
agents:
  area: devices
  can: "Add a part to a panel of the project or take one out, as the person does by hand, by changing its text."
  reach: ["data.put_file"]
  words: [add, remove, palette, make a panel]
---

A panel file (DEV-41) is made and filled in the window. Its parts are unlocked by "Arrange" (DEV-42).

- **The list.** While a panel is unlocked, its tile lists the parts that can be added. First come the plain ones: groups and
  texts. Then come the items of a connected device, in the groups of its API. A click on an item adds the part that fits it
  best: a button for a call without arguments, a switch, a choice or a field for a value that is set, a reading for one that is
  only read. Small buttons add the others, such as a slider or a chart. An item that no part fits is off and says why.
  The list has a fixed height and scrolls, so it never moves the parts under the pointer.
- **Where a part goes.** Into the picked part, or beside it where nothing stands in it. Without a pick it goes into the first grid
  or free area, at the next free place.
- **By drag.** The name of an item in the tree of a device is dragged onto the unlocked panel, recorded or not. In a grid or a
  free area it stands where it is dropped. It is the drag of TL-383.
- **Remove.** Delete, the menu of a part and a button over the panel take the picked part out, with what stands in it.
- **Inside a part.** A grid, a free area or a section in a part of a grid is arranged by "Arrange inside" in the menu, or by
  Enter. The parts around it rest then. "Back" returns.
- **Make a panel** in the head of a device's generic view lists its items to tick. The new file has a section with a grid for each
  group of the device. It opens unlocked. A file that exists is not written over.
- **The file.** Each step writes the same file as an edit by hand does, and is one undo step. Only the words concerned change. A
  device that the panel does not name yet gets its line in `uses` in the same step.

A panel grants nothing by this: a part that sets a value changes the list of the panel, and the person is asked for it again.

What stays open:

- A setting of the project is added in the text only.
- The label, the limits and the span of a part are changed in the text only.
- The dedicated panels of a device have no "Make a panel"; its generic view has.
- An item of what is loaded in a slot of a device is refused: a panel names devices alone.
