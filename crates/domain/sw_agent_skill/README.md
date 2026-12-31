# sw_agent_skill

Puts the skill for coding agents (`skills/scopewright`, part of each release) into the folders those agents read, keeps it at the app's release, and takes it away.

- `Skill::look` says what is at each place and what an install would write there. It changes nothing.
- `Skill::install` and `Skill::remove` take a `PersonsHand`, which only the button in the window and the question at a terminal make. An install does what the `Look` it is given showed, or nothing where something changed since.
- `Skill::renew` leads what the app made itself to the release that runs. It adds nothing.

The places are `~/.agents/skills/scopewright` and, where `~/.claude` is there, `~/.claude/skills/scopewright`.

What the app made is written down in `skill.toml` in the install's folder, before it is made. Something counts as made by the app only when that record names it and it is still as recorded: a link that leads where the record says, or a copy with its mark whose files have the recorded SHA-256. Everything else is left alone and told: a folder, a file, a link to elsewhere, a copy that somebody changed. No folder on the way may be a link, and neither may the home folder.

On Linux and macOS it is a link into the release's folder. Windows allows links only to an administrator or in developer mode, so there it is a copy with a mark that names the release, always, so that it behaves the same on every PC. Both ways run in the tests on every system that has links.
