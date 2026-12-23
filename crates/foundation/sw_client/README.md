# sw_client

Connects a program outside the app to its command API: finds the running app, starts one without a window, shows the token of its tile.

Layer `foundation`. A shell until the app serves its command API on a socket of its own (SCR-3): it reserves the name
and the edge to `sw_api`.
