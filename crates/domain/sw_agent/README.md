# sw_agent

Agents that run in a tile of the app (AI-25): which programs, how each one starts, the token that ties one to its tile,
and its life.

Layer `domain`, without egui. The tile itself is `sw_agent_ui`; the program runs in `ve_pty` there. `Agents` is the
table of the process: a program belongs to it, so it goes on while its tile moves to another window, and ends once no
tile shows it.

- `Preset`, `find`, `ShellEnv`, `command`: Claude, Codex, Gemini, a shell or any command, and its command line (AI-26).
- `Token`, `Seat`, `Agents`: who connects from which tile (AI-27).
- `KeptTile`, `KeptHere`: what the project keeps of a tile, and what only this PC keeps (AI-25).
- `line_of`: the line that hands something of the timeline to an agent (AI-29).
