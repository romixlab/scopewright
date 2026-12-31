# Withdrawn module programs

A module program signed by Scopewright starts without a question (DATA-23). When one turns out to be faulty or dangerous, it is
withdrawn: its files are named in a signed list, and the app then no longer starts them.

This folder holds that list once there is one:

- `list.txt`: the list. Each one has a higher number than the last, and keeps the programs of the last.
- `list.txt.minisig`: its signature, by the release key or its backup. The key of the nightlies does not count.

Both files belong together and are committed together. Each build embeds them, and the release workflow puts them into the manifest
that the app's update check reads. They travel there as the texts `withdrawn-modules` and `withdrawn-modules.minisig`.

## Withdraw a program

You need the KeePassXC database with the release key, `minisign`, `keepassxc-cli`, and `gh` logged in for the repository. The PC
must not run nightlies. You also need the very program that was given out, with its `.shape` file beside it, for each system.

1. Set `SCOPEWRIGHT_RELEASE_KDBX` to the path of the database.
2. Write and sign the new list. The reason is one sentence that people read in the app, at most 300 bytes:

   ```sh
   just module-withdraw "It writes past the end of a table." path/to/program path/to/program.exe
   ```

3. Read the list that it shows, then type the password of the database and that of the key. Both files are written only when the
   signature fits.
4. Commit both files, so that every later build and release has them.
5. Send the list to the people who run a release already. Each command shows what it does and asks first:

   ```sh
   just withdrawn-send stable
   just withdrawn-send beta
   ```

`just withdrawn-send stable --dry-run` publishes nothing. The channel `nightly` gets the list with the next nightly, as the
manifest of a nightly cannot be signed anew.

## What the app does with it

The app takes the list with its next update check, without a request of its own. A person who turned updates off gets it with the
next version. A program on the list does not start, and one that runs is ended within a few seconds. The page "Module programs" of
the settings says which one was withdrawn, why, and since when. The person can still allow it there by hand.

A list that is damaged, not signed, or older than the one in use changes nothing, and the page says so. So a list is never taken
back by an older one. To let a program start again, publish a new version of it.
