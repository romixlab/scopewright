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

## Rules

- **A control shows the thing it changes.** A limit is a mark on the live value. An off time is a dip whose end is
  dragged. A switch is a gap in the wire.
- **Two reds.** The brand red is only a thin mark of what is picked or where you are: a cursor, a playhead, the
  lower edge of a choice, an outline. It never fills an area and never says a state. Trouble has its own red, always
  with a word or an icon, so form tells the two apart as well as tone.
- **Green is live, blue is work under way.** Neither is used for anything else. A choice has a neutral fill.
- **One colour per kind of value, on every panel and on the timeline:** voltage, current, power, USB data, SBU, CC,
  header, VIO.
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
