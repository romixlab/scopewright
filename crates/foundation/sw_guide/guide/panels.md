# Write a panel

A panel is a text file of the project, `files/panels/NAME.kdl`, in KDL 2. The app draws it with the widgets of its own device
panels: values, fields, switches, buttons and charts of one or more devices, and settings of the project.

1. Read the names of the items first: `list` under the device's commands, `devices.ROLE`. A panel names an item by the same path
   after the name it gives the device: `psu.output.voltage`. `api` is the crate of the device's API, without its version.

2. Put the file in. The same call with `"replace":true` changes it, and an open tile shows the change at once.

```json
{"tool":"execute","arguments":{"path":"data.put_file","args":{"part":{"path":"files/panels/supply.kdl","at":"0 B","content":{"Text":"panel supply title=\"Bench supply\" words=1 {\n    uses {\n        device psu api=\"my_supply\" help=\"The supply on the bench\"\n        setting timeline-fold-lanes help=\"Whether lanes start folded\"\n    }\n    section output title=\"Output\" {\n        field set-v to=\"psu.output.voltage\" label=\"Set voltage\" max=(V)24 step=(mV)10\n        switch on to=\"psu.output.enabled\" label=\"Output\"\n        reading i of=\"psu.output.measured_current\" label=\"Current\" digits=4 warn-above=(A)2.5\n        chart trend of=\"psu.output.measured_voltage\" span=(s)30 label=\"Voltage\"\n    }\n    button restart does=\"psu.restart\" label=\"Restart\" {\n        off-when \"psu.output.enabled\" is=#true why=\"Switch the output off first\"\n    }\n    switch fold to=timeline-fold-lanes label=\"Fold the lanes\"\n}\n"},"is_last":true,"replace":false}}}}
```

3. Show it to the person: the kind `panel-file` of `layouts.open_widget`, on the `Data` source `files/panels/supply.kdl`. The Data
   page opens it with a double click.

## The words

All words with their limits stand in "The text of a panel" of `docs/ww_panel.md` in the repository `vhrdtech/ww_stdlib`.

- Groups: `section`, `row`, `tabs`. They hold other parts.
- Parts that show: `text says=`, `reading of=`, `status of=`, `progress of= min= max=`, `chart of= span=`, `table of=`.
- Parts that set: `field to=`, `slider to= min= max=`, `switch to=`, `choice to=`. `button does=` calls a method without arguments.
- A number carries its unit: `(mV)10`. It converts to the unit of the item; another kind of unit keeps the part off.
- `setting` takes a key of a setting that a project may set, with `-` for each dot.

- Groups with places: `grid columns=`, whose parts have `column= row= column-span= row-span=`, counted from 1, and
  `free area-width= area-height=`, whose parts have `x= y= width= height=` in points. The person can move the parts by hand, which
  changes these words in the file: read the file again before you write it.

`canvas`, `settings`, `value` and `call` need a module, so they are off.

## What a panel may do

A panel grants nothing. Before it sets anything, the person allows it once with the list of what it sets. Another list asks
again, and no command gives that permission. Each call passes the gate, and one that destroys or resets asks each time.

A part that cannot work is off and says why: no such item, another type or unit, no such device. A bad text names its line in the
tile, and the last good panel stays. No command tells these to you: ask the person what the tile says.
