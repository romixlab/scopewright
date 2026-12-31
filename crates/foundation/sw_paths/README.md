# sw_paths

Config, data and cache folders per release channel.

Layer `foundation`. `Folders` names the app's folders under one root that the binary chooses. They are the layout
files with the saved layouts inside, the projects, and the app's own logs. An agent's relative file paths lie in these folders, and its writes stay inside them unless the setting
`agents.write_anywhere` is on (`sw_actors::confine`).

`is_kept_from_others` says whether only the person and the system can write to a folder, for the programs on PATH (DATA-24).

`Folders::split` puts the projects and the untitled spills under the person's `~/Scopewright` (`this_user_folder`); `migrate_projects` moves them there once from the data folder and never overwrites a name.
