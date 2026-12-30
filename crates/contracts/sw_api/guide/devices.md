# Use a device

A device's own commands lie under its role: `devices.pw0`. They come from the device, so they differ by product and
firmware: list them, do not guess. The examples are a small device's; `[0]` picks one of several alike.

1. The devices found and the roles bound to them are `hub.devices` and `hub.roles`. `hub.connect` opens a role's device
   when it is not open yet. An open device's commands:

```json
{"tool":"list","arguments":{"prefix":"devices.pw0.uart"}}
```

```json
{"tool":"describe","arguments":{"path":"devices.pw0.uart[0].configure"}}
```

2. Read a property, or call a method that only reads. The answer is the bare value.

```json
{"tool":"batch","arguments":{"calls":[{"path":"devices.pw0.plug.vbus"},{"path":"devices.pw0.uart[0].capabilities"}]}}
```

3. Write a property: `value` in place of `args`.

```json
{"tool":"execute","arguments":{"path":"devices.pw0.bank[0].threshold","value":1200}}
```

4. Call a method with its arguments by name.

```json
{"tool":"execute","arguments":{"path":"devices.pw0.uart[0].configure","args":{"config":{"baud_rate":"115200 Bd","data_bits":"Eight","parity":"None","stop_bits":"Stop1","mode":"Asynchronous","prevent_back_feed":false,"idle_chars":"2 char"}}}}
```

5. Act on hardware. This waits for the person, who may allow it once or for a while.

```json
{"tool":"execute","arguments":{"path":"devices.pw0.plug.vbus_cycle","args":{"off":"500 ms"}}}
```

6. Send bytes: hex, one item per chunk. `68690a` is "hi" and a line feed. This asks too.

```json
{"tool":"send","arguments":{"path":"devices.pw0.uart[0].tx","items":["68690a"]}}
```

7. Look for I2C devices, a bus transfer and so a question to the person.

```json
{"tool":"execute","arguments":{"path":"devices.pw0.i2c[0].i2c_scan"}}
```

8. Take what a device sends now, without a recording. To keep it, record it (topic `record`).

```json
{"tool":"follow","arguments":{"path":"devices.pw0.plug.current","limit":3}}
```

9. Write new firmware. `firmware.check` looks the latest release up, `firmware.status` tells it and how far an update is.
   `firmware.update` asks the person each time. The device leaves the session for about a minute: tell the person to
   leave it plugged in. `firmware.uses` tells what it records and drives, which the update ends.

```json
{"tool":"execute","arguments":{"path":"firmware.status"}}
```

The effects in `list` say what a command does. `read` and `edit` run at once. `actuate`, `outbound`, `persist`, `reset`
and `destructive` ask the person, unless they granted it. `permanent` and `unprotect` are
refused: only a person does that, by hand.

A device with a `lifecycle` level tells what it did last to protect itself, which programs have an output armed, and what each
level does without a program. To set how long it waits for a ping, read `lifecycle.levels`, then execute
`lifecycle.set_time` with a `level` as read there and `time` in milliseconds (`null` for the device's own);
`lifecycle.stop_without_host` has the level stop without a program. Both ask as `persist` does. The device says why it
refuses a time. Older firmware has only `lifecycle.set_level`, with both: `without_host` is `"Stop"` then.
`keep_going_without_host`, `"KeepGoing"` and `reset_levels` are refused: ask the person to do it on the device's card.

A role that is gone or a device that is unplugged answers an error: tell the person, do not try other roles.
