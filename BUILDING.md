# Building Scopewright

Scopewright is a Cargo workspace. On Linux, `cargo build --release -p scopewright` builds the app once Rust is
installed; [README.md](README.md) shows how to run and install it. This page describes the build on Windows, which
needs a few tools that Linux has by default.

## Branches

| Branch | Holds | Tests |
|---|---|---|
| `nightly` | finished work, as soon as it is done | all of it compiles, and the tests each change adds or touches passed |
| `beta` | a point of `nightly`, released as `X.Y.Z-beta.N` | the full run goes on while the beta is in use |
| `main` | the stable release | a beta whose full run is green and that proved itself in use |

A fix for a beta lands on `beta` first; `beta` is then merged back into `nightly`. `main` only moves by fast-forward to
a commit of `beta`.

The update channel `nightly` (PLAT-84) offers builds of the branch `nightly`, stamped `X.Y.Z-nightly.YYYYMMDD.N`. Each
is started by hand: `just nightly` builds the newest commit, `just nightly COMMIT` an older one. There is no timer.

## Building on Windows

Scopewright builds on Windows 11 x86_64 with the Microsoft Visual C++ (MSVC) toolchain. All of its git dependencies
are public, so the build needs no keys or tokens.

### Tools

Install these four tools with winget, from a PowerShell prompt that runs as an administrator:

```powershell
winget install --id Git.Git --exact --source winget --scope machine
winget install --id Rustlang.Rustup --exact --source winget
winget install --id Casey.Just --exact --source winget --scope machine
winget install --id Microsoft.VisualStudio.2022.BuildTools --exact --source winget --override "--quiet --wait --norestart --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended"
```

- Git for Windows provides `git` and the bash that runs the recipes of the justfile.
- Rustup installs Rust. Its default host must be `x86_64-pc-windows-msvc`, which `rustup show` names. The workspace's
  `rust-toolchain.toml` pins the Rust version, and rustup installs it at the first build.
- Just runs the recipes of the justfile.
- The Visual Studio 2022 Build Tools with the C++ workload ("Desktop development with C++") provide Microsoft's linker
  and the Windows SDK. The `--includeRecommended` option adds the SDK.

Open a new PowerShell window afterwards, so that `PATH` holds the new tools.

### Build and install

Clone the repository and build the app in release mode:

```powershell
git clone https://github.com/romixlab/scopewright.git
cd scopewright
cargo build --release --locked -p scopewright
```

The first build downloads every dependency and compiles about 530 crates. On a 12-thread CPU, the compile takes
about 8 minutes after the download. The app is `target\release\scopewright.exe`. To put it on `PATH`, run `just install`, which calls
`cargo install` into `%USERPROFILE%\.cargo\bin`.

### What differs from Linux

- The release build is a Windows (GUI) program, so it opens no console window. A command such as
  `scopewright --version` prints only when its output goes to a pipe or a file, for example
  `scopewright --version | Out-String` in PowerShell. A terminal of its own loses the line (PLAT-4 in
  [FEATURES.md](FEATURES.md)).
- `scopewright mcp` connects an agent to the running app over a named pipe. An agent starts it with pipes on its
  standard input and output, so it works as on Linux. Over ssh, start it as `cmd /c scopewright mcp`: PowerShell does
  not wait for a GUI program and may keep the input for itself. Without input it ends with an error.
- `scopewright call` prints its result only to a pipe or a file, such as
  `cmd /c "scopewright call session.list 2>&1" | Out-String` in PowerShell. Give the JSON as `@FILE`: each shell changes
  quotes in its own way.
- The 3D mouse page says that the build has no 3D mouse: the app reads it through spacenavd, which runs only on Linux
  and macOS.
- `just test` needs cargo-nextest (`cargo install --locked cargo-nextest`). `just coverage` also needs
  cargo-llvm-cov (`cargo install --locked cargo-llvm-cov`). `just lint` needs spirit_level, which runs on Linux only.
