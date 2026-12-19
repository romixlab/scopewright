# Git for Windows' bash at its default place, so the recipes run unchanged on Windows; the `bash` on PATH there may
# be WSL's. Its system bashrc fails under -u, so no startup files
set windows-shell := ["C:/Program Files/Git/bin/bash.exe", "--noprofile", "--norc", "-euo", "pipefail", "-c"]

# `just jobs=N <recipe>` caps build and test parallelism for that run; unset leaves cargo's and nextest's defaults.
jobs := ""
export CARGO_BUILD_JOBS := if jobs != "" { jobs } else { env_var_or_default('CARGO_BUILD_JOBS', num_cpus()) }
export NEXTEST_TEST_THREADS := if jobs != "" { jobs } else { env_var_or_default('NEXTEST_TEST_THREADS', 'num-cpus') }

# Bare `just` only lists the recipes
default:
    @just --list

# The tests. `just test`: all of them. `just test --changed`: only the crates changed against main and their dependents
test *flags:
    {{ if flags == "--changed" { "changedtests run" } else { just_executable() + " test-all " + flags } }}

# Unit tests and the headless egui_kittest UI tests, then the doctests (nextest does not run those)
test-all:
    cargo nextest run --workspace --all-targets
    cargo test --workspace --doc

# Checks only, never edits (`cargo fmt --all` fixes formatting, `spl check --fix` the exact spirit_level fixes)
lint:
    spl check

# Run the app from the workspace
run:
    cargo run

# Refresh the kittest image snapshots after an intended visual change (then commit tests/snapshots/*.png)
snapshots:
    UPDATE_SNAPSHOTS=1 cargo nextest run --workspace --all-targets

# Save the API snapshot of each crate of stored types at a release (then commit their api_snapshots/*.ron)
api-snapshots:
    WW_API_SAVE=1 cargo nextest run -p sw_items -E 'test(evolution)'

# `perch release` runs it after its version bump. A contract whose schema/unreleased.json changed gets VERSION + 1
# and schema/vN.json; the crates of stored types save their API snapshots.
# Write the files a release adds: numbered contract schemas, API snapshots
release-files:
    SW_RELEASE_FILES=1 cargo nextest run -p sw_api --no-capture -E 'test(=release::release_files)'
    {{ just_executable() }} api-snapshots

# After a release tag is pushed (PLAT-50): waits for the release workflow, verifies each package's attestation and
# checksum, signs the manifest with the minisign secret key at SCOPEWRIGHT_RELEASE_KEY (default: minisign's own
# ~/.minisign/minisign.key), publishes the draft and moves the channel's manifest. ve-release comes from the
# vhrd_egui commit Cargo.lock pins, as in the release workflow. FLAGS go to `ve-release sign`: `--dry-run`, or
# `--passphrase-stdin` with the passphrase piped in (`keepassxc-cli show -s -a Password DB ENTRY | just ...`).
# Sign and publish the release VERSION
release-sign version *flags:
    cargo install --quiet --locked --root target/release-tools --git https://github.com/vhrdtech/vhrd_egui --rev "$(grep -A2 '^name = "ve_launch"$' Cargo.lock | sed -n 's/^source = ".*#\([0-9a-f]*\)"$/\1/p')" ve_release_cli
    target/release-tools/bin/ve-release sign --app scopewright --repo romixlab/scopewright --version {{ version }} --keys deploy/release-keys --secret-key "${SCOPEWRIGHT_RELEASE_KEY:-$HOME/.minisign/minisign.key}" --wait {{ flags }}

# LIB: eventfull, vhrd_egui, wire_weaver, or any crate of a git dependency; every crate of its repo moves. ALSO:
# crates of the git dependencies LIB shares, moved to their newest commit, as cargo moves the part LIB uses: one
# commit per repo (`just test-against eventfull REV wire_weaver`). A library runs it before its release tag, in a
# check checkout: it changes Cargo.lock there.
# The full tests with library LIB moved to commit REV
test-against lib rev *also:
    cargo update -p {{ if lib == "eventfull" { "eventfull_core" } else if lib == "vhrd_egui" { "ve_basics" } else { lib } }} --precise {{ rev }}
    {{ if also == "" { "true" } else { "cargo update " + prepend("-p ", also) } }}
    {{ just_executable() }} test-all

# Re-render the window icon and the Windows installer's icon from deploy/scopewright.svg
icon:
    rsvg-convert -w 256 -h 256 deploy/scopewright.svg -o crates/product/scopewright/assets/icon_256.png
    magick -background none deploy/scopewright.svg -define icon:auto-resize=256,64,48,32,24,16 deploy/scopewright.ico

# binkeep's kept releases where it is installed (the set links the entry and icon, KEEP-36), else cargo install and
# a copy of the two files.
# Build scopewright and put it on PATH once, with its launcher entry and icon
[unix]
install:
    cargo build --profile deploy --locked
    if command -v binkeep >/dev/null; then {{ just_executable() }} install-kept; else {{ just_executable() }} install-plain; fi
    -gtk-update-icon-cache ~/.local/share/icons/hicolor

# cargo puts it in %USERPROFILE%\.cargo\bin, which rustup's installer adds to PATH. The Start menu entry is
# PLAT-5's packages.
# Build scopewright and put it on PATH once
[windows]
install:
    cargo install --locked --path crates/product/scopewright

# The set of deploy/binkeep.toml from target/deploy, with the entry and icon it links
[private]
install-kept:
    mkdir -p target/deploy/deploy && cp deploy/scopewright.desktop deploy/scopewright.svg target/deploy/deploy/
    binkeep list put scopewright {{ justfile_directory() }}/deploy/binkeep.toml
    # the plain copies an older `just launcher` put where binkeep now links (after the list is accepted)
    test -L ~/.local/share/applications/scopewright.desktop || rm -f ~/.local/share/applications/scopewright.desktop
    test -L ~/.local/share/icons/hicolor/scalable/apps/scopewright.svg || rm -f ~/.local/share/icons/hicolor/scalable/apps/scopewright.svg
    binkeep install scopewright {{ justfile_directory() }}/target/deploy

# Without binkeep: cargo install, and the entry and icon copied where the app launcher looks
[private]
install-plain:
    cargo install --locked --path crates/product/scopewright
    install -Dm644 deploy/scopewright.svg ~/.local/share/icons/hicolor/scalable/apps/scopewright.svg
    install -Dm644 deploy/scopewright.desktop ~/.local/share/applications/scopewright.desktop
    -update-desktop-database ~/.local/share/applications

# Bring this PC up to main: pull, install, check the version against HEAD
deploy:
    test -z "$(git status --porcelain)" || { echo "local changes, refusing to deploy:"; git status --short; exit 1; }
    git pull --ff-only
    just install
    scopewright --version | grep -q "$(git rev-parse --short HEAD)"
