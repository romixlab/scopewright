# sw_process

Starts a program of ours over its standard input and output, limits its memory, confines it and ends it.

Layer `foundation`. The host calls `start` and gets a `Running`: its input, its output and, at the end, why it ended.
A `Program` is made of a `Running` for a host that must never wait: a thread waits for its end and tells it, and a kill from
any thread takes the program with all it started. `on_runtime` puts its pipes on a tokio runtime. Both are what the link to
a module needs. The program calls `confine` first and `Confined::limit_memory` once its threads are there. This crate knows neither
scripts nor messages. The walls are those of eventfull's module host, `eventfull_module_host`, on every system.

| | Linux | Windows | macOS |
|---|---|---|---|
| Memory | `RLIMIT_DATA` and `RLIMIT_AS`, set by the program on itself | a job object, set by the host | the host looks at its size and ends one past the limit |
| Files and network | Landlock, as far as the kernel has it | an app container without capabilities | not closed: Apple's calls for it are deprecated |
| Other programs | a filter of system calls | the same container | not closed |
| Ends with its host | its input ends | the job closes, and its input ends | its input ends |
