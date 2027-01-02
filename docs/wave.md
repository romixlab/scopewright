# The Portwright wave

Sixteen pieces are written at the same time, each by a session of its own. This page says what each piece owns, which
types and functions of the base it calls, and the rules a compiler and `just lint` would otherwise tell. The
[feature files](../features) say what is built.

- [How a session works](#how-a-session-works)
- [Read first](#read-first)
- [How a panel is built](#how-a-panel-is-built)
- [The pieces](#the-pieces)
- [Tests](#tests)
- [House rules](#house-rules)

## How a session works

A session writes code and tests **without compiling**: no `cargo`, no `just lint`, no `just test`. The driver compiles
at landing. So look every name up in its source before using it, and copy the forms of the files named here.

1. Read this page, then the files of [Read first](#read-first).
2. Edit only the files your piece owns. New files go beside them, as modules of a file you own
   (`src/power.rs` with `mod cycle;` and `src/power/cycle.rs`).
3. Commit on your branch, one logical change each. The commit's `Tested:` line says `not compiled, written blind`.
4. Update the feature file of your piece: `status`, `summary`, `code`, `tests`.
5. Give the driver your CHANGELOG line in the ready note, at most 20 words, with the feature ID.

**No piece edits these.** The driver changes them at landing; name what you need in the ready note.

| File | Why |
|---|---|
| `CHANGELOG.md`, `FEATURES.md`, `ARCHITECTURE.md`, `README.md`, `features/areas.toml` | Sixteen edits of the same lines; two are generated |
| `Cargo.lock`, the root `Cargo.toml`, `crates.toml` | The dependencies are in place |
| `lib.rs` and `tests/it/main.rs` of a crate that several pieces share | The modules are declared |
| `crates/*/schema/*.json` | The driver writes the schema of a changed contract |
| `tests/snapshots/*.png` | Drawn at landing; write the `snapshot_options` call, not the picture |
| `sw_panels`, `sw_device_panels`, `sw_tree`, `sw_panel_testkit`, `sw_mock_portwright`, `sw_portwright/src/words.rs` | The base, used by all; only piece 16 edits `sw_device_panels` |

A crate's `lib.rs` holds lines such as `use ve_device as _;` for crates that no code names yet. Leave them, also once
your code names the crate. A dependency your own crate lacks goes into its manifest with `{ workspace = true }` if the
root manifest has it, and into the ready note.

If the device's API or `ve_device` lacks what the mockup shows, leave that part out and name it in the ready note with
the mockup's page. Do not work around it.

## Read first

The sources of the pinned libraries lie in `~/.cargo/git/checkouts`. If a folder is missing there, the repository is in
`~/git`; use the commit that `Cargo.lock` names.

| What | Where |
|---|---|
| How to compose a panel | `vhrd_egui-*/c7f5ada/style_book/panels.md` |
| A whole panel: plain data in, `Vec<Ask>` out | `vhrd_egui-*/c7f5ada/ve_device/src/gallery/power.rs` |
| The picture of a board and of a plug | `vhrd_egui-*/c7f5ada/ve_device/src/gallery/board.rs` |
| The look of every panel, and its rules | [design/mockups/portwright](design/mockups/portwright/README.md), pictures in `png/` |
| The device's API | `portwright-*/d8e8e0a/portwright_api/src/lib.rs` |
| The interfaces it mounts: GPIO, ADC, log, counters | `ww_stdlib-*/a37fb5f/` |
| The Meter panel, the example to copy | [the model](../crates/domain/sw_portwright/src/meter.rs), [the panel](../crates/ui/sw_portwright_ui/src/meter.rs), [its tests](../crates/ui/sw_portwright_ui/tests/it/meter.rs) |

## How a panel is built

Three parts, each in a file of its own:

1. The **model** is plain data in a domain crate. It names what it wants of the device and takes each value. It knows
   nothing of the screen.
2. The **view** draws the model and gives back what the person asked for.
3. The **requests** go to the device. The panel changes only when the device has answered.

The base does the rest: it finds the device of the role, follows it, survives an unplug, shows what waits and what was
refused, and keeps the panel in the layout.

### The model

`sw_tree::live::Model`, here cut from the meter's:

```rust
#[derive(Debug, Clone, Default)]
pub struct Meter {
    /// Voltage and current now.
    pub reading: Option<MeterReading>,
    /// Over how long one value is averaged.
    pub window: Option<Second>,
}

impl Model for Meter {
    async fn plan(_device: &Device) -> Result<Plan, Error> {
        Ok(Plan::new().follow("meter", &["reading"], Millis::new(50)).read("meter.window"))
    }

    fn take(&mut self, value: &Value) -> Result<(), Error> {
        match value.name.as_str() {
            "meter.reading" => self.reading = Some(value.read()?),
            "meter.window" => self.window = Some(value.read()?),
            _ => {}
        }
        Ok(())
    }
}
```

Every field is an `Option`: it is empty until its first value, and stays empty on a firmware that lacks the item.

| Part of a plan | For |
|---|---|
| `.follow(level, &[names], min)` | Observed properties (`observe` in the API), each change at most every `min` |
| `.follow_beating(level, &[names], (min, max))` | The same, and at least every `max` although unchanged: a value drawn over time |
| `.read(name)` | A property that cannot be observed: read when the device comes up and after each request |
| `.call(name)` | A method without arguments that only reads |
| `.open(name)` | A counted or reliable stream without arguments; each item comes as a `Value` |

- `level` is `"plug"`, `"device.settings"` or `""` for the root. Names in `take` are whole: `plug.vbus`.
- `const READ_EVERY: Option<Millis<u32>>` reads the `.read` and `.call` parts again at that interval.
- `plan` is `async` and gets the device: a bank asks it for its pins. `device.path()` is the element the panel was
  opened on, `gpio[0]`. `value.element("pin")` gives `(3, "mode")` for `gpio[0].pin[3].mode`.
- `value.at` is the device's time of the value, where it says one.
- `missed(&mut self, name, items)` tells the model that a stream lost items. It does nothing unless the model has it.
- What a stream sends is untrusted and grows: keep it in a `VecDeque` with a named `_MAX`.

### The view

`sw_device_panels::DeviceView`, and `sw_device_panels::role_panel!` that registers it. The macro call is in your shell already:

```rust
sw_device_panels::role_panel! {
    kind: "portwright-meter",
    title: "Meter",
    about: "Voltage, current and power of the plug, and the totals since the last reset.",
    traits: [("portwright_api", "PowerMeter")],
    view: MeterView,
}

const RESET: &str = "meter.reset";
const WINDOW: &str = "meter.window";

enum Ask {
    /// The totals to start anew.
    Reset,
    /// This averaging window.
    Window(Second),
}

#[derive(Default)]
struct MeterView;

impl DeviceView for MeterView {
    type Model = Meter;
    type Ask = Ask;

    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Meter>) -> Vec<Ask> {
        let mut asks = Vec::new();
        device.card(ui).show(ui, |ui| {
            let amps = device.model().reading.as_ref().map(|reading| reading.current.to_f64());
            ui.add(Value::new("current", "Current to the device.", Number::amps(amps)).big().state(device.state()));
            let about = "Charge, energy, time and peak start again at zero.";
            let reset = ui.add(PanelButton::new("Reset", about).state(device.state_of(RESET)));
            asks.extend(reset.clicked().then_some(Ask::Reset));
        });
        asks
    }

    fn send(device: &mut DevicePanel<Meter>, ask: Ask) {
        match ask {
            Ask::Reset => device.send(RESET, |device| async move {
                device.call::<_, ()>("meter.reset_totals", &()).await?;
                Ok("The totals start at zero.".to_owned())
            }),
            Ask::Window(window) => device.send(WINDOW, |device| async move {
                device.write::<_, MeterError>("meter.window", &window).await.map_err(words::told)?;
                Ok::<_, Failed>(format!("One value is averaged over {}.", Number::secs(Some(window.to_f64()))))
            }),
        }
    }
}
```

- What only the panel knows, such as a text being typed, is a field of the view. It is not saved.
- `draw` never sends and never blocks. It also never keeps a value of the device: show `device.model()`.
- `stats` names one or two values that stand beside the tab.

| `DevicePanel` | What it gives |
|---|---|
| `card(ui)` | The `DeviceCard`, a `PanelCard` which opens with the device: its colour, its role, its kind ("Portwright B153 rev B"), and what to say when it is away. The panel's title is on its tab only |
| `state()` | The `State` of a part that only shows |
| `state_of(request)` | The `State` of the control that sends `request`: at work, refused with the reason, or as `state()` |
| `known(name)` | The `State` of what shows or sets the item `name`: disabled with the reason on a firmware without it, else `state_of(name)` |
| `known_as(name, request)` | The same where the request has another name than the item |
| `held(request, hold)` | `state_of(request)`, disabled with the reason `hold` when there is one. `held_back(state, hold)` does it to any state |
| `missing(name)` | Why this item cannot be had, for `PanelCard::not_here`: what this board never has |
| `is_waiting(request)` | Whether it is on its way; a second `send` of it does nothing |
| `send(request, make)` | Sends; the `Ok` text or the refusal appears in the foot of the card, after the note of the panel |

### The calls to a device

All are methods of `sw_tree::typed::Device`, all go through the gate, so an agent and the log see the same call.

| Call | For |
|---|---|
| `read::<T>(name)` | A property |
| `write::<T, E>(name, &value)` | A property declared with an error type `E`: `PowerError`, `VioError`, `MeterError`, `PdSourceError` |
| `set::<T>(name, &value)` | A property without an error type |
| `call::<A, T>(name, &args)` | A method that answers a plain `T` |
| `ask::<A, T, E>(name, &args)` | A method that answers `Result<T, E>` |
| `open::<A, T>(name, &args)` | A counted or reliable stream |
| `indices(name)` | The elements of an array: `uart`, `gpio[0].pin` |
| `has(name)` | Whether the firmware has the item |

`args` are the arguments in the order of the API: none is `&()`, one is the argument itself, `&level`, more are a tuple,
`&(off, release_sbu, after)`. A tuple of one does not compile.

**A quantity is sent as a whole number.** The firmware reads `u16`, `u32` and `i32`, and refuses a quantity made of a
float. `sw_portwright::send` makes them: `send::volts(Volt::base(1.8))` is 1800 mV; `amps`, `watts` and `secs` go the same way.
Each gives a `Result`: a value that is not a number, infinite or beyond the dongle's numbers is a `NotSendable`.
The panel makes `Ask::Refused(REQUEST, why)` of it, and `send` hands it to `device.refuse(REQUEST, &why)`: the control
and the foot say the reason, and nothing is sent.
What was read from the device goes through it too before it is sent back. Never `Volt::base(x as f32)`.

**A refusal is never dropped.** A write can be refused with a typed error. Use `write::<_, E>` for each property that
declares one, never `set`: `set` cannot tell why. Then `.map_err(words::told)?` turns the error into plain words.
`told` knows the four errors of Portwright's own API. The errors of the mounted interfaces, `GpioError`, `AdcError`,
`UserInfoError`, read as text already: a plain `?` is enough.

`sw_portwright::words` is the one place for the texts of refusals:

| Function | For |
|---|---|
| `told(CallError<E>)` | The error of any call with a typed refusal; also names who holds a part ("In use by the power meter") |
| `told_plain(Error)` | The error of `set` and `call`, which declare no type; names the holder too |
| `action_refusal(&ActionOutcome)` | Why a press of the dongle's button did nothing; `None` when it was done |
| `held(&Cause)` | An owner in words. A cause of a newer firmware reads as one, so no panel matches on `Cause` itself |

### The parts to draw with

From `ve_device`. Each takes a name, a sentence for its tooltip, and `.state(..)`. Look up the exact signature in
`ve_device/src` before using one.

| Part | For |
|---|---|
| `PanelCard`, `Section`, `block`, `row`, `row_with` | The frame, a group, a framed area, a name before a control |
| `WireSwitch`, `Wire`, `PlugEnd` in `wire_row` | A switch as a gap in the wire |
| `WordSwitch`, `Choice`, `Tick` | On or off in words, one of several, a yes |
| `Value` with a `Number` | A value with its unit: `Number::volts(Option<f64>)`, `::amps`, `::watts`, `::secs`, `::of`, `::count`, `::text` |
| `LimitBar` | A limit as a mark on the live value |
| `Lane`, `Traces` | The last seconds of a value |
| `Dip` | A power cycle: an off time whose end is dragged |
| `Steps` | The steps of an update |
| `TextEntry`, `PanelButton`, `ContactBox` | A text, a button that says what it does and how much, a relay |
| `BoardPicture`, `PlugFront` | The board and the plug from its front |
| `PanelLine`, `Strip` | A panel in one line, and in 64 points |

- `show` gives an `Asked<T>`: `wanted` is what the person asked for just now.
- A colour comes from the `Kind` of the value or from the `State`, never from a number of your own.
- Outside of `ve_device`, colours and spacing are `ve_theme` tokens, notices are `ve_theme::props::notice`.
- Everything is reached by Tab and pressed by Enter, and has a tooltip.

### An event or a value on the timeline

Every stream and every observed property of a device records as a track without any code. The track shows raw fields
until a describer tells its items as text. Write one in your domain module and submit it there:

```rust
inventory::submit!(sw_describe::Linked { make: || Arc::new(InputEvents) });
```

`InputEvents` implements `sw_describe::Describe`; its `kind()` names the crate and the path of the item's type,
`portwright_api` and `InputEvent`. The describers in `sw_i2c` are the example. The crate needs
`inventory = { workspace = true }` in its manifest: add it.

### A decoder

`sw_decode_api` is the contract. A decoder crate exports one `pub static DECODER: DecoderKind`. It is registered in
`crates/product/scopewright/src/decoders.rs` already.

- `Decoder::feed` gets an `Input { port, span, item }`: the item's bytes, not yet read. What a wire carried can be
  wrong. A message that cannot be read becomes an item that says so.
- `Decoder::gap` drops or marks the message in the making. `Decoder::finish` writes it as it is.
- The output goes to `out.put(port, span, &bytes)`. In a test `Vec<Decoded>` is an `Output`.
- The crate is `no_std` with `alloc`, and builds for a microcontroller: no `std`, no threads, no clock.
- A decoder parses untrusted input. It needs a fuzz target in `fuzz/fuzz_targets/`, its corpus in
  `fuzz/corpus/<target>/` in git, and an ordinary `#[test]` that replays the corpus.

## The pieces

`P` stands for `crates/domain/sw_portwright/src`, `U` for `crates/ui/sw_portwright_ui/src`. Each panel's test file is
in `tests/it` of its UI crate and named as its module. Mockups are pages of
[design/mockups/portwright](design/mockups/portwright/README.md).

| # | Piece | Feature | Owns | Mockup |
|---|---|---|---|---|
| 1 | Meter | PWR-2 | `P/meter.rs`, `U/meter.rs`: built, the example | `meter` |
| 2 | Power switches | PWR-1 | `P/power.rs`, `U/power.rs` | `power`, `overview-a` |
| 3 | Plug, SBU, VIO, pin owners | PWR-3 | `P/pins.rs`, `U/pins.rs`, `U/board.rs`, `P/board.rs` and its `assets` | `pins`, `overview-b` |
| 4 | PD source and contract | PWR-4 | `P/pd.rs`, `U/pd.rs` | `pd` |
| 5 | Decoder host | DEC-1 | `sw_decode`, `sw_decode_ui`, `sw_link`, `sw_worker`, `sw_library/src/decoders.rs`, `sw_commands/src/session/sources.rs` | none |
| 6 | PD message decoder | DEC-5 | `sw_decode_usb_pd`, `sw_items/src/pd.rs` | `pd` (the messages) |
| 7 | Register maps, BQ769x2, register editor | DEC-2, I2C-3 | `sw_regmap`, `sw_regmap_ui`, `sw_decode_bq769x2`, `sw_items/src/registers.rs`, `sw_library/src/regmaps.rs`, `sw_i2c_ui` | none |
| 8 | GPIO table and edges | GPIO-1, GPIO-2 | `sw_gpio`, `sw_gpio_ui` | `pins` (the header) |
| 9 | ADC channels as tracks | ADC-1 | `sw_adc`, `sw_devices/src/streams.rs`, `sw_commands/src/sources.rs` | none |
| 10 | Device info and counters | DEV-2 | `P/info.rs`, `U/info.rs` | `device` |
| 11 | Device settings | DEV-3 | `P/settings.rs`, `U/settings.rs` | `device` |
| 12 | Firmware update | DEV-4 | `sw_dfu`, `sw_devices_ui/src/firmware.rs` | `device` |
| 13 | Device log | LOG-1 | `sw_log`, `sw_log_ui` | `device` |
| 14 | Button, switch, hub and SWD events | TL-2 | `P/inputs.rs`, `U/inputs.rs` | `small`, `device` |
| 15 | Clock drift, recording on after a reconnect | DEV-6, TL-4 | `sw_clock`, `sw_devices/src/clock.rs`, `sw_device_capture/src/record.rs`, `sw_session_clock/src/lib.rs`, `sw_commands/src/record.rs` | none |
| 16 | Asking before dangerous calls | DEV-34 | `sw_device_panels`, `sw_portwright_ui/tests/it/asking.rs` | `farm` (a button for many) |

What each reads and asks, and what the mock serves of it:

### 2. Power switches

- Reads: `plug.{vbus, vbus_mode}`, `header.{vbus_sw, vbus_sw_mode, relay}`, `meter.reading` for the live value.
- Writes: `plug.vbus_mode` and `header.vbus_sw_mode` (`PowerError`); with `set`: `header.relay`.
- Asks: `plug.vbus_cycle(off, release_sbu, after)`, `plug.vbus_pulse(off, after)`, `plug.usb_cycle(off, with_vbus)`.
- `VbusState::Tripped(GuardTrip)` says why a guard cut: show it in words, with a describer for the track.
- The mode has Off, On and Auto. The switch says on or off, the limit marks say what the guard watches.
- Mock: all of it. `with(|state| ..)` sets `plug_vbus`, `header_vbus`, `relay`, `reading`.

### 3. Plug, SBU, VIO and pin owners

- Reads: `plug.{data, orientation, cc}`, `sbu.{function, level, pullups}`, `header.io_function`,
  `vio.{level, range, target}`.
- Writes: `vio.level` (`VioError`); with `set`: `plug.data`, `plug.orientation`, `sbu.pullups`.
- Asks: `sbu.release()`, `sbu.route_usb(enabled)`, `header.release_io()`, `vio.detect()`.
- `U/board.rs` holds the real board as `BOARD`: outline, parts and contacts. `boardart.js` of the mockup, function
  `pinTone`, says which contact gets which colour.
- The owner of a pin is a `Cause`: use `words::held`. The plug's UART as a serial port comes with a newer firmware as
  a new cause; it then reads right without a change.
- Mock: all, with `vio.detect` and `vio.target`. Both are not served with a fixed supply (`set_plug_supply`).

### 4. PD source and contract

- Reads: `plug.pd.{source, state}`, `plug.cc`, `meter.reading`.
- Writes: `plug.pd.source` (`PdSourceError`).
- `pd_log` is a stream of `PdRecord`: open it for the arrows of the last messages, with a `_MAX`. Its time is 32-bit
  microseconds and starts again every 71.6 minutes.
- The panel shows frames as they are. Names of messages come from piece 6 over the timeline.
- Mock: `MockPortwright::start_scene(Scene::Phone)` negotiates and sends the log; the other scenes send none.

### 5. Decoder host

- `sw_decode::{decoders, decoder}` list what the app links. Fill `sw_library/src/decoders.rs` from them.
- `attach_decoder` and `detach_decoder` in `session/sources.rs` are the commands. The input tracks are read and the
  output tracks written through `sw_capture`.
- A decoder that fails must not end the session: `NotAnItem` is counted and shown, a panic ends one worker.
- `DECODERS_MAX` 256, `PORTS_MAX` 16 are the limits of `sw_library_api`.
- The Decoders panel is a widget without a device: `DecodersWidget` in `sw_decode_ui/src/panel.rs`. Its test opens it
  with `Bench::show`.

### 6. PD message decoder

- Input: `PdRecord` of `portwright_api`. `Rx` and `Tx` carry at most 30 bytes: header, then data objects.
- Output: `sw_items::pd::PdMessage`, which this piece defines; `PD_MESSAGE_PATH` is its path.
- Times of the output come from the `span` of the input, not from the record.
- Tests feed bytes of real messages from the USB PD specification, and broken ones.

### 7. Register maps, BQ769x2 and the register editor

- `sw_regmap` is data: registers, bit fields, enumerations, scaling with units. It is `no_std`.
- The decoder reads I2C calls and transactions (`sw_items`) and writes `sw_items::registers::RegisterAccess`.
- `sw_library/src/regmaps.rs` serves `library.regmaps` and `library.regmap`, page by page.
- The editor lives in `sw_regmap_ui` and is shown inside the tile of an I2C bus. It writes with the tile's own I2C
  commands, so each write is on the bus's track.

### 8. GPIO table and edges

- The panel is of one bank, `device.path()`: `gpio[0]`. Reads `name`, `capabilities`, and per pin of
  `indices("gpio[0].pin")`: `mode`, `pull`, `speed`, `input_level`, `output_level`, `capabilities`. Only `pull` and `speed` are properties; the
  others are methods, so `.call` in the plan. Levels cannot be observed: use `READ_EVERY`.
- Asks: `set_mode(mode, initial)`, `set_output_level(level)`, `toggle()`, `configure(config)`. Writes: `pull`, `speed`
  (`GpioError`).
- A pin held by something else is refused with a cause: keep its row, disabled, with the holder.
- `sw_gpio/src/edges.rs` has the describer of an edge. Opening `event(enabled)` for a recording is piece 9's.
- Mock: all but `pin[].event` and writes of `speed`. Feed the edges with `mock.feed(path, at, &item)`.

### 9. ADC channels as tracks

- `adc.read(channel)` is a method, `adc.capabilities()` lists the channels. A recording has to poll it at a rate the
  person sets.
- This piece also lets a stream with arguments record: `Blocked::Arguments` in `streams.rs`, for the edges of piece 8.
- Mock: all, 9 channels.

### 10. Device info and counters

- Reads: `device.variant`, and the levels `device.{firmware, last_reset, board, uid, label, counters}`. Look up what
  each holds in its `ww_stdlib` crate.
- Writes: `device.label.name` and `device.label.notes` (`UserInfoError`). `MAX_NAME_LEN` and `MAX_NOTES_LEN` are the
  longest.
- Mock: `device.counters.{read, reset, watch}` are not served: give the answer with `mock.answer(path, &value)`.

### 11. Device settings

- Reads and writes `device.settings.*`: `plug_vbus_at_boot`, `button_action`, `meter_window`, `meter_deadband`,
  `uart_plug`, `plug_vbus_cut_current`, `vio_at_boot`, `plug_vbus_reverse_margin`. Asks `reset()`.
- `button_action` and `uart_plug` have no error type, so `set`. `vio_at_boot` has `VioError`, the two of the meter
  `MeterError`, the others `PowerError`.
- A write is kept over a power cycle and applies at once where the setting has a live value. The mode of plug VBUS and
  VIO apply at the next start: say so beside them.
- **The button's action is shown as working, never disabled.** `ToggleVbus`, `CycleVbus` and `ToggleData` are sent; on
  a refusal the control goes back to the device's value and shows the reason.
- Mock: all.

### 12. Firmware update

- The device takes no image over its API. `device.dfu` has only `node`. `device.boot.reboot(Updater)` starts the
  chip's own bootloader, and the image goes over USB DFU from the PC.
- `sw_dfu` therefore holds an interface of ours with four steps: check, restart, write with the bytes done, back with
  the new version. A failure is typed and says whether the flash was touched.
- Several devices are updated one after another. The first failure stops the rest.
- Tests use a fake of that interface. The real updater comes from a Portwright crate later.
- In a browser the panel shows the version and says that the desktop app does the update.
- The model reads `device.dfu.node.node` and the running version from it.

### 13. Device log

- `device.log.DEFMT` names the firmware the frames belong to; `device.log.frames` is the stream. A frame is decoded
  with the table of that firmware's file.
- Without the file, a frame is shown as bytes with the reason, never dropped.
- Keep a bounded number of lines, and say how many were lost.
- Mock: `frames` is not served: feed it with `mock.feed`, and a gap with `mock.lose`.

### 14. Button, switch, hub and SWD events

- Follows: `inputs.{button, switch}`, `hub.state`, `swd.session`. Reads: `inputs.button_action`, `swd.mode`. Opens the
  stream `inputs.events`.
- Asks: `hub.recover()`, which drops the dongle's own USB link for about 2 s. Writes: `inputs.button_action`.
- `InputEvent` is `Pressed`, `Released`, `Switched` or `Acted { action, outcome }`. `Acted` comes after its `Pressed`,
  for `CycleVbus` at the end of the cycle, and not at all with the action off.
- `words::action_refusal(&outcome)` gives the reason a press did nothing. `ToggleVbus` brings VBUS back only if a press
  switched it off. After a trip or a forced off a press is refused: `PowerError::Latched`.
- Show the choice of the action as working, as in piece 11.
- Describers for the events, the hub's phases and the SWD session go into `P/inputs.rs`.
- Mock: all. `with(|state| state.click_button(100))` presses; also `press_button`, `release_button`, `move_switch`.

### 15. Clock drift, and recording on after a reconnect

- `sw_clock` maps a device's time onto the host's. It reads the clock once at the start today; the drift is to be
  followed while a recording runs.
- A stream that ended is opened again once its device is back, with a gap on its track.
- Mock: of `clock` only `clock.now`. Give the time map with `mock.answer`. `Bench::unplug` and `Bench::plug` take the
  dongle away and back.

### 16. Asking before dangerous calls

- `DevicePanel::send` holds a call that is destructive, permanent or a reset until the person says yes, also when it
  persists too: `meter.reset_totals`, `device.settings.reset`, `hub.recover`, `boot.reboot`.
- An effect of persist alone does not ask in a panel. Its control says what it sets and can be moved back, so a name, a
  setting and a slider act at once.
- The device view (DEV-27) asks about persist too. Agents are asked as their policy says.
- The change is inside `DevicePanel` and `role_panel!`: no panel changes, and no panel builds a question of its own.
- `asking.rs` tests it with real panels: a setting runs at once, `meter.reset_totals` and Defaults ask, a no sends
  nothing. A test that clicks such a control clicks "Send it" next.

## Tests

A panel's test runs the real panel over the command API on Portwright's own mock:

```rust
use egui::vec2;
use egui_kittest::kittest::Queryable as _;
use sw_panel_testkit::{Bench, shows, snapshot_options, until};
use ww_si::Millis;

#[test]
fn reset_starts_the_totals_anew() {
    let bench = Bench::start();
    bench.mock.with(|state| state.totals.charge = ww_si::Coulomb::base(3.6));
    let mut h = bench.open("portwright-meter", "meter", vec2(420.0, 500.0));
    until(&mut h, "the charge", |h| shows(h, "charge: 1.00 mAh"));
    h.get_by_label("Reset").click();
    until(&mut h, "the question", |h| shows(h, "Send it"));
    h.get_by_label("Send it").click();
    until(&mut h, "the answer", |h| shows(h, "The totals start at zero."));
    bench.mock.advance(Millis::new(100));
    until(&mut h, "no charge", |h| shows(h, "charge: 0.00 mAh"));
    h.snapshot_options("meter", &snapshot_options());
}
```

- `Bench::open(kind, path, size)` opens the panel; `path` is the level it shows, `gpio[0]` for an element.
- `until` draws frames until the text is there. Never sleep and never count frames.
- `shows` looks in lines of the form `name: value unit`. A tooltip is not in them.
- The mock's clock stands still. After a change call `bench.mock.advance(..)`, or an observed value never comes.
- `bench.mock.with(|state| ..)` changes the dongle. `feed`, `lose` and `answer` stand in for what it does not serve; the
  [README](../crates/tests/sw_mock_portwright/README.md) lists that.
- Reach the mock only through `sw_mock_portwright`: it re-exports `mock` and `Scene`. No other crate names
  `portwright_mock`.
- `Bench::on(MockPortwright::start_scene(Scene::Phone))` starts with a scene.

Each panel has at least: a value of the device appears, a request does its effect, a refusal shows its reason, the last
values stay when the dongle leaves, one snapshot. The model has unit tests with `Value::of(name, at, &value)`, without
a mock.

## House rules

What the compiler, clippy and `just lint` would say:

**Size.** A function has at most 80 lines and complexity 10, a file 600 lines. Split a panel into one function per
section.

**Units.** A number with a unit has a typed unit: constants, fields, arguments and locals. `Millis<u32>`, `Micros<u32>`,
`Count<Item, u64>` of `ww_si`; `Volt`, `Ampere`, `Second` for quantities of the API.
- No `Duration` in a constant or a public function. `.into()` makes one from `Millis<u32>` where `std` wants it.
- No `const VOLTS: f64` and no local named `secs` that holds a plain number. `Second::base(..)` is not `const`; a
  constant is a whole number of a small unit: `Millis::new(8_000)`.
- `f64` appears only between `.to_f64()` and a `Number`, and in what `LimitBar` gives back.

**Errors.** No `unwrap`, `expect`, `panic!` or indexing on what a device, a file or a person gave. An error is typed and
keeps its cause. Tests may use `expect("what it is")`.

**Not allowed.** `println!`, `unsafe`, `todo!()`, commented-out code, `#[allow]`. A lint that is wrong here gets
`#[expect(lint, reason = "..")]`, one of spirit_level `// spirit-level: allow(LINT) reason`. A planned part is
`// TODO(PWR-1): ..`.

**Limits.** Everything that grows from input has a constant with `_MAX` in its name.

**Docs.** Every `pub` item, field and variant has a doc comment; its first paragraph is one short sentence. A comment
says what is, not what was changed. Links are `[Type]`, and never to a private item.

**Tests of a UI crate** link the panel only through `use sw_gpio_ui as _;` in `tests/it/main.rs`. It is there; without it
the kind is unknown.

**Web.** Every crate here builds for the browser. What needs the OS stands behind `cfg(not(target_arch = "wasm32"))`,
and the panel shows the reason in its place.

**Copies.** Two functions that are alike in several crates fail the lint. What two panels need belongs into the base:
ask for it in the ready note.

**Text.** Short, plain sentences in the panel. A button says what a click does and how much: "Cut 500 ms". Abbreviations
have a tooltip.

**Commits.** `feat(power): cycle the plug from the panel (PWR-1)`: at most 60 characters, imperative, lowercase after
the colon. The body has at most 5 lines and ends with `Tested:`.
