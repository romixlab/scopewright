# Projects

A word in capitals stands for a value of an earlier answer. A project is one file, `NAME.wwt`: its recordings, tables,
scripts, comments and layouts. An open one is a session with a number. Your calls go to your default project; `project`
beside `path` names another.

1. What is open, which project is yours, how much it holds and whether it lies in RAM or on disk:

```json
{"tool":"batch","arguments":{"calls":[{"path":"session.list"},{"path":"session.current"},{"path":"session.project.storage"}]}}
```

2. Save a new project under a name. This asks the person. You write inside the projects folder, by a path relative to it:
   PATH is the last part of the free path the app proposes, such as `pw0-2026-12-17.wwt`. A file that is there is never written over. After that `session.project.save` is enough.

```json
{"tool":"query","arguments":{"path":"session.project.suggest_path"}}
```

```json
{"tool":"execute","arguments":{"path":"session.project.save_as","args":{"path":"PATH"}}}
```

3. Take your own last change back. `session.history.redo` does it again, `session.history.revert` takes back an entry by
   its id, also of somebody else: ask the person first.

```json
{"tool":"execute","arguments":{"path":"view.mark","args":{"target":{"Time":"1 s"},"name":"checked","kind":"Note"}}}
```

```json
{"tool":"execute","arguments":{"path":"session.history.undo"}}
```

4. A setting of this project alone, for all who open it. A value is TOML; without one the key is taken out.
   `data.settings` tells which are ignored and why. The person's own settings no command changes: topic `app`.

```json
{"tool":"execute","arguments":{"path":"data.set_setting","args":{"key":"timeline.fold_lanes","value":"true"}}}
```

```json
{"tool":"query","arguments":{"path":"data.settings","args":{"after":null}}}
```

5. A second project beside it. SESSION is its number, given back as `project`. `session.open` opens a file the same way.
   The person's window stays where it is, and your default too, until `session.attach`.

```json
{"tool":"execute","arguments":{"path":"session.new","args":{"name":"second"}}}
```

```json
{"tool":"query","arguments":{"path":"session.current","project":"SESSION"}}
```

6. Close it. Unsaved changes refuse that; to drop them is the person's decision.

```json
{"tool":"execute","arguments":{"path":"session.project.close","project":"SESSION"}}
```

## What to know

- `session.recent` lists projects to open again, `session.untitled` those a crash left unsaved.
- `session.compare` lays open projects over each other on one timeline, `session.align` moves them; `session.similar`
  lists the open ones with the same sources.
- `session.tapes` renames, moves, extracts and removes recordings. A removal asks the person.
- `session.notify` shows the person a short notice, `session.set_colour` colours a project's tab.
- An older project may hold scripts in an old form: `data.bring_in_old` brings them in.
- Follow what changes, without the data: `session.history.changes`.
- To copy a project, copy `NAME.wwt` and the folder `NAME.files` beside it, while it is closed.
