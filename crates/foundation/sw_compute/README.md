# sw_compute

The one pool all analysis work runs on: as many cores as the machine has or a setting says, at low priority, in turns
between the jobs.

Layer `foundation`, builds for wasm32. `shared()` is the pool of the process; `analysis.threads` sets how many threads
compute at once (PLAT-88).

| Work | Call | Gives way |
|---|---|---|
| an async job | `Pool::spawn` | at `next_turn().await` |
| work that blocks | `Pool::run` | at `give_way()` |
| a piece of work on a thread of its own | `Pool::enter` | at `give_way()` |
| equal parts of one piece | `Pool::for_each` | the threads that help leave after a part |

- At most `Pool::threads` threads compute at once. A thread that waits for its turn, and a job that waits for its
  input, take no core.
- Turns go round in the order they were asked for. A job that has the cores alone keeps them without a pause.
- A job that is stopped ends at its next turn, and its core goes to the next in line.
- The pool's threads run at low priority: nice 10 on Linux and Android, `NSThread`'s priority on macOS. Windows and
  other systems offer no call for it in safe code, so there the threads run at normal priority; fewer threads in
  `analysis.threads` keep cores free.
- On Linux a thread inherits the priority of the thread that starts it. Work on the pool therefore starts no thread
  that later serves a recording or a device; `is_computing()` tells a host that it is asked from such work.
- On wasm32 there are no threads: the same calls run the work on the calling thread, and `next_turn` lets the page draw.
