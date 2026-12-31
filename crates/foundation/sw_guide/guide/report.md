# Bug reports

When Scopewright itself misbehaves, you can fill in a bug report for the person. A window opens with it. They read it,
change it, and send, save or close it. You never send it, and nothing leaves the PC by your call.

Before you offer one:

1. Rule out a wrong call: read the command with `describe`, and the values it answered.
2. Rule out wrong data: is the track empty, the range elsewhere, the device gone?
3. Look for another way to what the person wants, and tell them.
4. Offer the report once, in one sentence. Open it only when they say yes. A no is an answer.

Fill it in with what you saw, in plain words. `guess` is what you think the cause is; the window calls it a guess.
`areas` are numbers of areas the person drew and gave you (topic `views`); without one it is `[]`. The app adds its
versions and its last log lines itself. Leave out names of projects, recorded values and paths, unless the person wants them in.
DRAFT is the answer.

```json
{"tool":"execute","arguments":{"path":"reports.draft","args":{"report":{"title":"The XY view stays empty","done":"Opened the XY view of two series tracks of one run.","expected":"A curve through their points.","seen":"An empty view. The table of each track shows its points.","guess":"The view reads a range without points.","areas":[]}}}}
```

The same call again changes the report that is open, but no text the person changed. `NotNow` means that you changed it
less than 10 seconds ago: the person reads it. `Busy` means that another report is
open: the person closes it first.

The person can send it privately to the developers, open a public issue or save it as a file. `reports.send` is theirs
alone, and the receipt number is shown to them. They can quote it to the developers. When a send fails, the window says
why and whether the report may have arrived anyway; the report stays there, and they can still save it.

What became of it: `Open`, `Saved`, `Sent` or `Closed`. That is all you are told. `Closed` can still become `Sent` when
the person closed it on its way.

```json
{"tool":"query","arguments":{"path":"reports.outcome","args":{"draft":"DRAFT"}}}
```
