# Scripts on the timeline

Scopewright can start a script when the timeline reaches a certain place. This page is for anybody who wants to explain a
recording step by step, repeat a test on the bench, or check recorded data against limits. It explains what each kind of
entry is for, how to make it, what the app asks before it runs a script, and how exact the timing is.

A script is a short program in the language Rhai that belongs to your project. It calls the same commands that you use in
the app: it can switch a supply, place a marker, or arrange the tiles. An entry ties a script to a place on the timeline.
Entries are shown in a lane of their own, called **Scripts**, which appears with the first entry.

There are five uses:

| Use | What starts the script | Example |
|---|---|---|
| Moment | Play crosses a point in time | Mark the place with the current that was measured there |
| Stretch | Play enters a span of time | Show other tiles and a caption during the boot |
| Bench run | You run a span against real devices | Set a voltage, wait, then switch a load on |
| Check | You ask for it, without playing | The supply stays between 4.75 V and 5.25 V |
| Trigger | A recording starts | Mark each dip of the current while you record |

Only play starts a moment or a stretch. Opening a project, zooming, and moving the playhead by hand start nothing.

## Running a script at a moment

A moment is an entry at one point in time. Its script starts once each time play crosses the point.

1. Right-click a lane at the time you want, and open **Run a script here**.
2. Choose a script of the project, or **New script** to begin with an empty one. A flag with the name of the script appears
   in the lane.
3. Press play.

The flag shows how it went: "running", "ran", "failed", or "ran 40 ms late". Play never waits for a script, so a script
that is not ready in time starts late. Up to eight scripts run at once, and any further one waits for a free place.

The menu of the flag has **Run now**, which starts the script wherever the playhead is, and **When it runs**. By default, an
entry runs only when play goes forwards, and at every pass of a loop. **Also backwards** and **Once per play** change that.
An entry whose script drives a device runs only forwards and only at normal speed.

A jump skips the moments between the old place and the new one.

## Running a script over a stretch

A stretch is an entry over a span of time. Its script starts when play enters the span, and the app stops it when play
leaves the span. Use a stretch for anything that has to end again, such as a caption or a supply that is on.

1. Select a span on the timeline.
2. Open the menu of the selection and choose **Run a script over this**.

A script can name a part that runs at its end, whatever the reason for the end is. This part is called `on_end`. The
following script shows a caption and takes it away when play leaves the stretch:

```rust
// scopewright 47
// Shows a caption for as long as play is in its stretch.
on_end(|| { view.caption(""); });
view.caption("The supply drops when the motor starts.");
loop { sleep(q("1 s")); }
```

The loop in the last line keeps the script running. Without it, the script would end at once, and `on_end` would take the
caption away.

If the script arranges the tiles, the arrangement from before the stretch comes back when play leaves it. If you moved a
tile in the meantime, your arrangement stays. An arrangement that a moment made stays too, because a moment has no end.

A pause does not end a stretch: its script goes on. When you click into a stretch while the timeline is paused, nothing
starts until you press play. **Stop all** at the head of the lane stops every script, and each one still runs its `on_end`.

For a guided tour, a script can also pause play and show a text with a **Next** button. The command is `view.wait_next`. When
you scroll or move a tile during a tour, the running script can no longer move the view. The next entry can again.

## Repeating a test on the bench

A bench run executes the entries of a span against real devices and records what the devices answer. The answers belong to
the present, so they cannot be stored beside older data. Therefore, a bench run always makes a new recording and keeps only
the distances between the entries. An entry that lies 2 s after the start of the span runs 2 s after the start of the run.

1. Select a span with entries.
2. Open the menu of the selection and choose **Run on the bench**.
3. Read the list of commands. Each step has its planned time.
4. Set how late a step may be, and start the run. The default is 20 ms.

Every step leaves a marker in the new recording at the time it really started. At the end, a line gives the result, for
example "12 steps, the latest 3.1 ms late". The button **Show the recording** opens the new data.

The run fails when a step is later than the limit, when a script ends with an error, or when a device is unplugged. The app
then sends no further step, stops the running scripts so that their `on_end` runs, and ends the recording. A script that
switches something on should therefore always switch it off in `on_end`, and name the safe value with `safe`:

```rust
safe(#{ "pw0.plug.vbus_mode": "ForceOff" });
```

The app sets this value also when the script hangs or its process dies. If the app or the PC itself dies, only a device that
guards its own outputs can still switch them off.

### How exact a bench run is

A command passes through three parts: the PC wakes the script, the call travels over USB, and the device acts. The delay of
some of these parts has been measured separately:

| Part | Measured | Conditions |
|---|---|---|
| Waking a program on the PC | 0.08 ms late in the median, at most 2.8 ms in 99 of 100 waits, 7.1 ms at worst | 4,000 waits of 5 ms on a busy Linux PC, with a plain timer in Python |
| One call over USB, there and back | 1.4 ms to 1.7 ms, or 1.3 ms through the device hub | Portwright; the first figures with newer firmware |
| One call on a loaded system | 66 ms to 114 ms, 348 ms at worst | Portwright, with a web connection in use beside the calls |
| Place of an event in the recording | About ±1.2 ms | The clocks of the device and the PC are compared every 10 s |

The whole path, from the planned time to the pin of the device, has not been measured. The figures suggest that a step
usually lands within a few milliseconds of its planned time, and that a rare step is 100 ms late or more. A desktop PC
cannot guarantee more. For this reason, the app measures the delay of each step, writes it into the recording, and fails the
run at your limit.

If you need an exact pulse, let the device make it. The commands `plug.vbus_pulse` and `plug.vbus_cycle` of Portwright switch
both edges with a hardware timer. You can call them up to 60 s before the pulse starts.

## Checking a recording against limits

A check answers whether a stretch of a track is as it should be. It reads recorded data, so it needs neither play nor a
device. Its script is an analysis: it reads one track, and it has no commands.

1. Select a span on a track.
2. Open the menu of the selection and choose **Check this**.
3. Choose what to check, such as **stays between two limits**, and enter the limits. **Script…** offers the analyses of your
   project.

The bar in the lane then says "ok" or "failed". A failed check gives the measured value, the limit, and the first place
where the limit was broken. Two other results are neither: "nothing to check" means that the span holds no data, and "of
older data" means that the data, the script, or the limits changed after the check ran.

**Check all** in the menu at the head of the lane runs every check, and **Export report** saves the results as one page. The
command line does the same without a window, for example in an automatic build:

```sh
scopewright check bench.wwt --report result.html
```

The exit code is 0 when all checks passed. It is 1 when a check failed or had nothing to check, and also when the project
has no checks.

## Reacting while you record

A trigger is an entry whose script starts together with a recording and ends with it. The script waits for a condition and
then acts: it places a marker, shows a notice, or stops the recording.

1. Put a script on the timeline as a moment. The place decides only where the flag is shown.
2. Open the menu of the flag, choose **When it runs**, and set it to **while recording**.
3. Start a recording. The lane shows "waiting", and how often the trigger has fired.

A noisy signal can meet a condition thousands of times. The script therefore asks `scripts.entries.fire` before it acts. The
answer is no after ten times in one minute, and the lane counts what was left out. The setting `per_minute` of the entry
changes this limit, up to 600.

A slow script never holds the recording up. It reads the data from the recording later, and the lane shows how far it is
behind.

### Waiting for an item without writing a script

To mark the first error frame, or to stop the recording at it, you do not need a script of your own:

1. Open the menu of the lane and choose **When an item matches…**.
2. Write the condition, for example `id == 0x80`. It is the same text that the filter of a lane takes, and the form offers
   the names of the fields.
3. Choose what happens: **Mark the item**, **Tell me**, **Stop the recording**, or **Run a script**.
4. Choose how often: at the first match of a recording, or at each match up to a number of times a minute.
5. Choose **Wait for it**, and then **Run them** on the card that lists what the script does.

The next recording arms it. The head of the lane shows "armed" and then how often it fired. A click there opens the menu with
the switch. Matches beyond the limit do nothing, and the card over the flag counts them.

An item cannot start a recording, because the app looks only at items that a recording writes.

## What the app asks before it runs a script

A script can switch real hardware, and a project can come from somebody else. The app therefore shows you what the scripts
would do before play starts them for the first time. A card says, for example, "Playing will run 3 scripts", and lists the
commands of each. You can choose **Run them** or **Play without them**. The Enter key never chooses **Run them**.

After that, play asks nothing until something changes:

| Change | Does play ask again? |
|---|---|
| The text of a script changed | Yes, whoever changed it |
| There is a new entry, or an entry has another script | Yes |
| You moved an entry or switched it off | No |
| An agent moved an entry that drives a device | Yes |

An entry that changes while the timeline plays is skipped, because no card opens over a running play.

Your agreement is stored on your PC and not in the project file. A project therefore cannot bring its own permission. When you
open a project from somebody else, its scripts are off, and play runs without them. **Show what they do** at the head of the
lane opens the same card, and **Run them** switches the scripts on.

An agent, that is, a program such as an AI assistant that works in the app beside you, can place entries and play the
timeline. It cannot agree in your name. What an agent plays runs with the permissions that you gave to the agent.

## Using a script as the start page

The start page can play a script of yours instead of the demo that comes with the app. This script is not an entry: it
belongs to your PC, not to a project, and it starts without a click.

1. On the start page, open the menu and choose **Design my start page**. A project opens with the script and, beside it, a
   tile that plays it.
2. Change the script and choose **Try** in its row **As a start page**.
3. Choose **Use as my start page** when you like the result.

**Shipped start page** in the same menu brings the demo back, and **Plain start page** plays nothing. Your own script is kept
in both cases. If the app twice fails to reach a working window, it shows the plain page by itself.

Nobody is asked before a start page runs, so its script can use only the following commands:

| Commands | What they allow |
|---|---|
| `capture.create_tracks`, `create_block_tracks`, `append`, `append_samples`, `append_levels`, `append_frames`, `finish`, `tracks` | Make tracks and fill them with data |
| `view.get`, `glide`, `pause`, `play`, `set_cursor`, `show` | Move and play the timeline of the start page |
| `layouts.open_widget`, `close_widget`, `widgets`, `reveal` | Open a timeline, a chart, or an XY view |
| `layouts.set_xy_grid`, `set_xy_screen`, `set_xy_tube` | Change how an XY view looks |
| `layouts.tiles.arrange`, `get` | Arrange the tiles inside the page |
| `session.analyses.start`, `list`, `drop` | Run the built-in analyses: spectrogram, filter, rate, bursts, heat map, and calculations on tracks |

The script cannot reach your devices, your files, the network, or your projects. It works in a project of its own that is
never saved. It can use up to six tiles, 64 tracks, 64 MB of data, and 64 MB of memory.

## What the browser version does not do

Each script runs in a process of its own, so that a faulty script cannot stop the app. A web page has no such processes. The
version of Scopewright that runs in a browser therefore shows the entries and the stored results of checks, but it starts no
script. Play passes over the entries and asks nothing. Bench runs, triggers, and new checks are switched off there, and so is
a start page of your own. The controls stay visible and give the reason.

## Examples to copy

The folder `crates/domain/sw_script/examples` has complete scripts to start from:

| File | What it shows |
|---|---|
| `entry_mark.rhai` | A moment that marks its place with the current measured there |
| `entry_layout.rhai` | A stretch that shows a tile large, with a caption |
| `entry_supply.rhai` | A stretch that holds a supply on, and switches it off at every kind of end |
| `entry_bench_step.rhai` | A step of a bench run that sets a voltage and fails when the voltage does not come |
| `entry_trigger.rhai` | A trigger that marks each dip of a current and shows a notice |
| `entry_item_mark.rhai` | A mark at the item that the entry waited for |
| `entry_item_tell.rhai` | A notice with the condition and the time of the item |
| `entry_item_stop.rhai` | A stop of the recording at the item |
