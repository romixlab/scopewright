# sw_agent_jobs

Measures how well an agent that knows nothing of Scopewright does jobs with it (AI-44).

```sh
just agent-jobs                       # six jobs once, about 0.8 million input tokens
just agent-jobs --full                # all twenty twice, about 8 million
just agent-jobs --only ask-jtag       # one job, nothing goes into the table
just agent-jobs --start draft.md      # with a draft of the start text
```

Layer `tests`. The runs use the login of `claude` on this PC, so no test and no other recipe starts them.

## A run

1. A bench: a session without a window over a fake Portwright and a fake CAN adapter, with three recordings, a sound, a capture
   of packets and a DBC file. All of it is made up. A person who allows everything answers each ask.
2. The bench is served on a socket of its own, as the app serves its own session.
3. The agent starts in an empty folder with one server: `sw_agent_jobs mcp`, the bridge to that socket. A job outside gets
   `scopewright` on the PATH in place of the server, and a shell in a sandbox without a network and without the home folder.
4. The log the agent writes is counted, and the check of the job looks at the session.
5. A model without tools reads all answers at once and marks wrong claims.

The logs go to `target/agent-jobs/`, the table to `features/ai/AI-44-job-runs.md`.

## A stranger

The numbers are those of somebody's first day, so nothing of the person may reach the agent. It gets no settings, skills,
commands, hooks, plugins, memory or other servers, no variables but those of the login, and folders of its own for what
programs keep. Only the login is the person's. `alone` checks the agent's first message, which names what it started with; a run
with anything more ends with an error.

## A new job

Add it to `jobs/` with what the person asks, in plain words and without a hint at a command, and with a check that looks at the
session. Then make its calls by hand in `tests/it/by_hand.rs`: the check has to say no before and yes after.
