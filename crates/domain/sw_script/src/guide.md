# Scripts in Scopewright

A script is written in Rhai and starts with the version of the commands it was written for: `// scopewright 45`.

A **program** calls commands by their path, as an agent does over MCP:

- `session.history.undo()` calls a method. Arguments go in order, or by name in one map: `session.new(#{ name: "Boot" })`.
- `devices.pw0.uart[1].config` reads a property, `devices.pw0.led = true` writes one.
- `q("3.3 V")` is a number with its unit. `+`, `-` and comparisons work on two of the same kind.
- `sleep(q("100 ms"))` waits. `print(value)` writes a line, `progress(3, 10)` fills the bar.
- `on_end(|| devices.pw0.supply.disable())` runs when the script ends, fails or is stopped, for at most 5 s.

An **analysis** is `fn analyse(input, settings)`. `input.mean(from, to)`, `min`, `max` and `edges` work over a whole
span. `track("name", "V")` makes a track, `.put(at, value)` adds to it.

A **decoder** has `fn feed(item, out)`, and may have `start()`, `gap(lost)` and `finish(out)`. It keeps its state in
`this`, and `out.put(item, "title", #{ name: value })` writes an item. `ok: false` marks it as bad.

What to know of Rhai: comments are `//`, a variable is `let a = 1;`, a function is `fn name(a) { }`, a map is `#{ }`.
`a & 1 != 0` is `a & (1 != 0)`: write `(a & 1) != 0`.
