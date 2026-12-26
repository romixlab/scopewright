# sw_step_run

A step of any module run on tables in memory, with its progress, a stop and a limit of memory.

`run` works on tables in memory, and what it makes is in memory too. The table that went in is never changed. `plan` says
what a step would make and reads no row.

Layer `domain`. It knows no module: whoever calls it gives one. It draws nothing.
