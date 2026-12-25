# sw_process

Starts a program of ours over its standard input and output, limits its memory, confines it and ends it.

Layer `foundation`. The host calls `start` and gets a `Running`: its input, its output and, at the end, why it ended.
The program calls `confine` first and `Confined::limit_memory` once its threads are there. This crate knows neither
scripts nor messages, so eventfull's module host can take its place.

| | Linux | Windows | macOS |
|---|---|---|---|
| Memory | `RLIMIT_DATA` and `RLIMIT_AS`, set by the program on itself | a job object, set by the host | no limit: the system documents none |
| Files and network | Landlock, as far as the kernel has it | not confined | not confined |
| Ends with its host | its input ends | the job closes, and its input ends | its input ends |
