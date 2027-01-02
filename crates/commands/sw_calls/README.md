# sw_calls

What the gate and the commands behind it share about a call: its arguments as text, who makes it, and what let it run.

Layer `commands`. The gate of `sw_commands` decides on every call and leaves a `Binding` in `Bindings` for one that is looked
at again as it runs. A command takes it out by its `BindingKey`. Nothing here decides or lets anything run.
