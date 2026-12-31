# sw_programs

The module programs of this PC for every contract (DATA-14): the folders they lie in, which of them the person allowed
and what for, the start and end of one.

Layer `domain`, builds for wasm32, where only the app's own modules are in use. `Programs` holds them; `in_use` gives
those of steps and readers, `ExportSide` is how the exports take theirs. Only the app's window allows a program, by a
`PersonsAct`, never a command, an agent or a script; one signed by Scopewright needs no such act (below). `closed` says whether a path lies in one of the folders.

What the person allowed is one text, `export_modules/allowed.txt` in the app's folder, which older versions read and
write too. They knew exports alone. What else the person agreed to is a line of a program's entry that those versions
keep and grant nothing by (`src/agreed.rs`):

| line of an entry | the person was asked about |
|---|---|
| none | exports |
| `usb ffff:0001 refused` | reading files |
| `usb ffff:0002 refused` | working on tables |
| `usb ffff:0003 refused` | working on tracks |

## Programs on PATH

A program named `scopewright-NAME` (Windows: `scopewright-NAME.exe`) in a folder of PATH is a module too (DATA-24). To be found
starts none. It needs its shape file beside it, `scopewright-NAME.shape` (Windows: `scopewright-NAME.exe.shape`), and the person's
answer or a signature, as in the module folders.

- A folder counts only where nobody but the person and the system can write, in it and in the folders above it. A relative and
  an empty entry of PATH do not count. On Linux the person's own group, with nobody else in it, may write too.
- The first of two programs with one name is listed, and hides the other. The module folders go before PATH, by the name of the
  program and by the id of its module.
- A link is followed once. The program has the name of the link, and its shape file and signature lie beside the program itself,
  in a folder that counts too. The answer holds for the bytes, so a link that leads elsewhere later asks again.
- `OnPath` names the hidden programs and the entries that do not count, for the page.

The app gives the value of PATH (`Programs::search_path`). A process that gives none reads no folder of it. The setting
`exports.path_programs` switches the search off (`Programs::use_path`).

## Programs signed by Scopewright

A module program that carries a valid signature of Scopewright starts without a question (DATA-23). It may do every kind of work
and use every permission that its shape file names. The page "Module programs" of the settings shows who signed it and what it may
do, and has the button that turns it off. A program without a signature, or with one that does not fit, waits for the person's
answer as before.

The signature lies beside the program, in a file with the program's whole name and `.minisig` at the end. It has the format of
[minisign](https://jedisct1.github.io/minisign/) and is made over this text, never over the program alone:

```text
scopewright module v1
id tech.vhrd.scopewright-raman
version 0.37.0
target linux-x86_64
program-sha256 <64 hex digits>
shape-sha256 <64 hex digits>
```

The first line names the purpose, so the signature of a release counts for no module. The other lines tie the signature to one
module, one version, one system, and one pair of files. The app makes the text itself from the files that lie there, and compares.

Two keys count: the release key and its backup, whose public halves the build embeds (`deploy/release-keys`). The key of the
nightlies does not count. A build without keys allows nothing by a signature.

### What the person answers counts more

When the person turns a signed module off, that is a line of `export_modules/signed.txt` beside the list, by the module's id. So
it also holds for later versions and in every running Scopewright. A module that the person refused something before keeps that
answer, until they press "Turn on". A `signed.txt` that does not read, or that other users could change, allows nothing.

On a system that cannot keep a program out of the person's files, a signed program starts too, like Scopewright itself. The page
says there that it can do whatever the person can.

An older version of a module that was signed once stays signed. To withdraw a version, publish a new one, and tell people to
delete the old one or to turn the module off.

### How to sign a module program

You need the KeePassXC database with the release key, `minisign`, and `keepassxc-cli`. The PC must not run nightlies.

1. Build the program for the release, and run it once with `--shape`. Every later change of either file ends the signature.
2. Set `SCOPEWRIGHT_RELEASE_KDBX` to the path of the database.
3. Run this in the repository, and read the text it shows:

   ```sh
   just module-sign path/to/program
   ```

4. Type the password of the database, then that of the key.

The recipe checks the new signature with `release.pub` before it writes `path/to/program.minisig`. Deliver the program, its shape
file, and the signature together. For a program of another system, name that system as well, for example
`just module-sign path/to/program.exe windows-x86_64`.
