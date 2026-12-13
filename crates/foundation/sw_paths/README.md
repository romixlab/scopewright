# sw_paths

Config, data and cache folders per release channel.

Layer `foundation`. `Folders` names the app's folders under one root that the binary chooses. They are the layout
files with the saved layouts inside, the projects, and the app's own logs. An agent's file commands stay inside these folders (`sw_actors::confine`).
