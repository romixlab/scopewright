# Write and use a panel

A panel is a KDL 2 text of the project, `files/panels/NAME.kdl`. The app draws it with the widgets of its own device panels:
values, fields, switches, buttons and charts of devices, and settings of the project.

1. Read the names of the items first: `list` under `devices.ROLE`. A panel names an item by that path after its own name of the
   device: `psu.output.voltage`. `api` is the crate of the device's API, without its version.

2. Put the file in. The same call with `"replace":true` changes it, and an open tile shows that at once.

```json
{"tool":"execute","arguments":{"path":"data.put_file","args":{"part":{"path":"files/panels/supply.kdl","at":"0 B","content":{"Text":"panel supply title=\"Bench supply\" words=1 {\n    uses {\n        device psu api=\"sw_fake_device\" help=\"The supply on the bench\"\n        setting timeline-fold-lanes help=\"Lanes start folded\"\n    }\n    section output title=\"Output\" {\n        field set-v to=\"psu.output.voltage\" label=\"Set voltage\" max=(V)24 step=(mV)10\n        switch on to=\"psu.output.enabled\" label=\"Output\"\n        reading i of=\"psu.output.measured_current\" label=\"Current\" warn-above=(A)2.5\n        chart trend of=\"psu.output.measured_voltage\" span=(s)30 label=\"Voltage\"\n    }\n    button restart does=\"psu.restart\" label=\"Restart\" {\n        off-when \"psu.output.enabled\" is=#true why=\"Switch the output off first\"\n    }\n    switch fold to=timeline-fold-lanes label=\"Fold the lanes\"\n}\n"},"is_last":true,"replace":true}}}}
```

3. Check it: each fault with its line, and what each part finds on the connected devices. `{"Text":"..."}` checks a text that is
   no file yet.

```json
{"tool":"query","arguments":{"path":"panels.check","args":{"panel":{"File":"supply"}}}}
```

4. Show it to the person, and read what its parts show. A part that is off says why.

```json
{"tool":"execute","arguments":{"path":"panels.open","args":{"name":"supply"}}}
```

```json
{"tool":"query","arguments":{"path":"panels.read","args":{"name":"supply"}}}
```

5. Use a part by its id. Where several devices have the API, `"devices":[{"device":"psu","role":"ROLE"}]` chooses one.

```json
{"tool":"execute","arguments":{"path":"panels.set","args":{"name":"supply","part":"set-v","value":"3.3 V"}}}
```

```json
{"tool":"execute","arguments":{"path":"panels.press","args":{"name":"supply","part":"restart"}}}
```

## The words

"The text of a panel" in `docs/ww_panel.md` of the repository `vhrdtech/ww_stdlib` has all.

- Groups: `section`, `row`, `tabs`.
- Places: in `grid columns=` a part has `column= row= column-span= row-span=`, from 1; in `free area-width= area-height=`
  `x= y= width= height=` in points. The person moves, adds and removes parts by hand too, which changes the file: read it before you write.
- Show: `text says=`, `reading of=`, `status of=`, `progress of= min= max=`, `chart of= span=`, `table of=`.
- A part that shows names a field of a struct by its path too: `psu.limits.over`. A control sets a whole value only.
- A chart draws any number, also one that the app has to read again each second.
- Set: `field to=`, `slider to= min= max=`, `switch to=`, `choice to=`. `button does=` calls a method without arguments.
- A number carries its unit, `(mV)10`, and converts to that of the item.
- `setting` takes a key that a project may set, with `-` for each dot.
- `canvas`, `settings`, `value` and `call` need a module, so they are off.

## What a panel may do

A panel grants nothing. `panels.set` and `panels.press` ask the person as the same call without a panel does: each time for one
that resets or destroys.

For their own clicks the person allows a panel once what it sets. `panels.list` tells whether they did. No command gives that
permission: ask the person to press "Allow this panel" in the tile.
