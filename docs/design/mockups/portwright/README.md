# Portwright panels: mockups

Design only, no app code. Open a page in a browser: it answers clicks, drags, hovers and the keyboard. `?light`
shows the light theme, `?still` stops the motion. Pictures are in [png/](png), made by `node shots.mjs`. 1 CSS px is
1 egui point.

## The pick

The person looked at three designs of the overview and kept all three, each for its own place:

| Page | Idea | Its place |
|---|---|---|
| [A, Path](overview-a.html) | The wires from the computer to the device. A gap in a wire is the switch. | The overview panel |
| [B, Board](overview-b.html) | The real board with its parts and pins | The top of the Pins panel, and a wide window |
| [C, Lanes](overview-c.html) | Each part as a lane of the last 8 s, with the switch at now | The compact view and the narrow strip |

## The panels

| Page | What it draws |
|---|---|
| [Power](power.html) | The path, each limit as a mark on the live value, the power cycle and the short pulse as the dip they make |
| [Meter](meter.html) | Current, voltage and power as lanes, the totals, the averaging window and the smallest move |
| [PD](pd.html) | Four lights for how far the two sides got, the offer as a bar, the messages as arrows |
| [Pins](pins.html) | The board, the plug from its front, who holds the SBU pins, VIO, the header |
| [Device](device.html) | Name, firmware and its update as steps, what it does at power-on, health, log |
| [Small sizes](small.html) | One line per panel at four widths, and the strip of 64 points |
| [Farm](farm.html) | Many dongles as tiles by computer, with one row of buttons for all or for the picked ones |
| [Beside the timeline](timeline.html) | The overview, the strip and the lines next to the lanes of the same dongle |
| [States](states.html) | Each kind of control in each state, the lights, colours, numbers, the tooltip. Start a style book here |

## Rules

- **A control shows the thing it changes.** A limit is a mark on the live value. An off time is a dip whose end is
  dragged. A switch is a gap in the wire.
- **Two reds.** The brand red is only a thin mark of what is picked or where you are: a cursor, a playhead, the
  lower edge of a choice, the outline of what the keyboard is on. It never fills an area and never says a state. Trouble has its own red, always
  with a word or an icon, so form tells the two apart as well as tone.
- **Green is live, blue is work under way.** Neither is used for anything else. A choice has a neutral fill.
- **One colour, one icon and one name per kind of value, on every panel and on the timeline:** voltage, current,
  power, USB data, SBU, PD, header, VIO.
- **On and Auto are not words on the switch.** The API has the modes Off, On and Auto. Here the switch says on or
  off, and the limit marks say what the guard watches.
- **Numbers never jump.** Monospace, fixed decimals, a thin space between thousands, the unit in its own place. An
  unknown value is a dash and its unit stays.
- **Every state has a look.** Waiting: dashes and no colour. Gone: the last values stay, greyed. Not possible now:
  hatched, with the reason on hover. Never on this device: one quiet line, "Not here", at the lower edge.
- **Every target is at least 24 points high and wide,** can be reached by Tab, pressed by Enter and moved by the
  arrow keys.
- **Real shapes.** The board, the connectors and the switches are the outlines from the board's KiCad file
  ([board.js](board.js), [parts.js](parts.js)).
- **The timeline says what was, the panel says what is.** A lane only shows: the limit in it is a line, not a mark to
  drag. The panel holds the controls.
- **One tooltip.** Pointing at a value lights it up in the lane and in the panel. Only the one under the pointer has a
  tooltip: name and state, what it means or why it cannot be used, and below a line what a click does.
- **When room gets short** a line gives up its second fact first, then the lane, then the name. The icon, the light,
  the number and the switch stay at every width.
- **A button for many says how many it reaches.** "Cut 5" leaves out the dongles that cannot be cut now.

## Example data

The values, log lines, PD messages and their times are made up. The limits, modes, phases and pins are Portwright's
own.

## Open questions

- Should a click on the farm's "Cut" act at once, or ask first when it reaches more than one dongle?
- The dongle stores what its button does, but firmware 0.25 does not act on it yet. Should the panel show the choice
  as not possible until then? It is drawn as working.
- The strip holds the switch, the power cycle and the values. Should the power cycle stay in it?
- Firmware updates of several dongles: all at once, or one after another?
