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

# Unit tests and the headless egui_kittest UI tests, then the doctests (nextest does not run those). No
# `--all-targets`: it builds an example as a test, and the tests of sw_worker start one as a program
test-all:
    cargo nextest run --workspace
    cargo test --workspace --doc

# nextest under cargo-llvm-cov, which needs the llvm-tools component. Doctests are not measured: cargo-llvm-cov runs
# them only on a nightly rustdoc. The table per crate comes from eventfull's eventfull-coverage, built from the commit
# Cargo.lock pins. A damaged profile is left out (`--failure-mode all`). A failing test is reported, but
# the report is still written: `just test` is the check.
# Test coverage: target/coverage/lcov.info, the HTML report in target/coverage/html, the table per crate
coverage:
    rustup component add llvm-tools
    cargo install --quiet --locked --root target/coverage-tools --git https://github.com/vhrdtech/eventfull --rev "$(grep -A2 '^name = "eventfull_core"$' Cargo.lock | sed -n 's/^source = ".*#\([0-9a-f]*\)"$/\1/p')" eventfull_coverage
    mkdir -p target/coverage
    cargo llvm-cov nextest --workspace --ignore-run-fail --failure-mode all --lcov --output-path target/coverage/lcov.info
    cargo llvm-cov report --failure-mode all --html --output-dir target/coverage
    target/coverage-tools/bin/eventfull-coverage target/coverage/lcov.info > target/coverage/summary.md
    cat target/coverage/summary.md

# uv builds the package with maturin and brings Python; the tests read projects sw_py_testkit writes for them
# Test the Python package (SCR-11): pytest over the built module
test-py *args:
    uv run --locked --project crates/faces/sw_py pytest crates/faces/sw_py/tests {{ args }}

# Runs jobs with a real agent on made-up devices and writes the table in features/ai/AI-44-job-runs.md. It uses the login of
# `claude`: about 0.8 million input tokens for six jobs, 8 million with `--full`. Never part of `just test`.
# Jobs for an agent, counted: `just agent-jobs`, `just agent-jobs --full`
agent-jobs *flags:
    cargo build -p scopewright -p sw_worker -p sw_agent_jobs
    target/debug/sw_agent_jobs {{ flags }}

# Checks only, never edits (`cargo fmt --all` fixes formatting, `spl check --fix` the exact spirit_level fixes)
lint:
    spl check

# Run the app from the workspace, with the worker beside it that runs scripts and decoders
run:
    cargo build --package scopewright --package sw_worker
    cargo run

# Build the app for browsers into target/web, with a manifest of its files, sizes and hashes (PLAT-6)
web:
    cargo run --locked --package sw_web_cli -- build

# Serve target/web to browsers on one address of this PC, such as 10.156.97.2:8000, until Ctrl+C
web-serve address:
    cargo run --locked --package sw_web_cli -- serve {{ address }}

# Test the web build in headless Chromium and Firefox, after `just web`; the pictures go to target/web-tests
test-web:
    cargo nextest run --locked --package sw_web_cli --run-ignored only --no-capture

# Refresh the kittest image snapshots after an intended visual change (then commit tests/snapshots/*.png)
snapshots:
    UPDATE_SNAPSHOTS=1 cargo nextest run --workspace

# Save the API snapshot of each crate of stored types at a release (then commit their api_snapshots/*.ron)
api-snapshots:
    WW_API_SAVE=1 cargo nextest run -p sw_items -p sw_net_items -p sw_usb_items -p sw_can_items -E 'test(evolution)'

# `perch release` runs it after its version bump. A contract whose schema/unreleased.json changed gets VERSION + 1
# and schema/vN.json; the crates of stored types save their API snapshots.
# Write the files a release adds: numbered contract schemas, API snapshots
release-files:
    SW_RELEASE_FILES=1 cargo nextest run -p sw_api --no-capture -E 'test(=release::release_files)'
    {{ just_executable() }} api-snapshots

# The site of the web build (PLAT-6) and its entry points. The upload key lies outside the repo: SCOPEWRIGHT_WEB_KEY holds
# its path, or the ssh config names it for the host. A path of a Portwright API moves only to a build whose
# portwright_api is that version or newer.
web-site := "--web-host scopewright.vhrd.tech --web-user sw-site --web-key-env SCOPEWRIGHT_WEB_KEY --web-entry index.html --web-entry 'ui/portwright-{api}/scopewright.js=portwright_api' --web-entry 'ui/b135-{api}/scopewright.js'"

# ve-release from the vhrd_egui commit Cargo.lock pins, as in the release workflow
_release-tools:
    cargo install --quiet --locked --root target/release-tools --git https://github.com/vhrdtech/vhrd_egui --rev "$(grep -A2 '^name = "ve_launch"$' Cargo.lock | sed -n 's/^source = ".*#\([0-9a-f]*\)"$/\1/p')" ve_release_cli

# Starts the nightly workflow on GitHub (PLAT-84) for the newest commit of the branch nightly, or for COMMIT, all 40
# digits of a commit on it. The app's channel nightly gets it once the packages pass their checks.
# Nothing else starts one, and a commit that the channel has already is not built again. For the newest commit it says
# first when that brings back a commit the channel went back from.
# Build, sign and publish a nightly now
nightly commit="":
    @{{ if commit == "" { "deploy/nightly-gone-back.sh" } else { "true" } }}
    gh workflow run nightly.yml -R romixlab/scopewright --ref nightly-signing -f commit={{ quote(commit) }}

# After a release tag is pushed (PLAT-50): waits for the release workflow, verifies each package's attestation and
# checksum, signs the manifest with the minisign secret key, publishes the draft, moves the channel's manifest and
# then the site of the web build. The key is the attachment scopewright.key of the entry "Scopewright signing key" in
# the KeePassXC database at SCOPEWRIGHT_RELEASE_KDBX; ve-release reads it into memory, never into a file. FLAGS go to
# `ve-release sign`, such as `--dry-run`. It refuses on a PC whose app follows the channel nightly or keeps a nightly.
# Sign and publish the release VERSION, and its web build
release-sign version *flags: && (_release-sign version flags)
    deploy/check-signing-pc.sh

_release-sign version flags: _release-tools
    target/release-tools/bin/ve-release sign --app scopewright --repo romixlab/scopewright --version {{ version }} --keys deploy/release-keys --key-database-env SCOPEWRIGHT_RELEASE_KDBX --key-entry "Scopewright signing key" --key-attachment scopewright.key --wait {{ web-site }} --web-later "just web-publish {{ version }}" {{ flags }}

# After an upload that broke, or to move the site back to an older version. It asks first. FLAGS go to
# `ve-release web-publish`, such as `--dry-run`.
# Move the site to the web build of the published release VERSION
web-publish version *flags: _release-tools
    target/release-tools/bin/ve-release web-publish --app scopewright --repo romixlab/scopewright --version {{ version }} --keys deploy/release-keys {{ web-site }} {{ flags }}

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

# Builds scopewright, its launcher and its decoder worker into a release folder as release.yml packs one, then `self install --local`
# adds it as a new kept release in ~/.local/lib/scopewright, on trial: `scopewright` on PATH, the menu entry and the
# icon. The update bar's menu switches back to an earlier one.
# Build scopewright and install it as a new release beside the kept ones
[linux]
install:
    cargo build --profile deploy --locked -p scopewright -p sw_launch -p sw_worker
    rm -rf target/deploy/release && mkdir target/deploy/release
    cp target/deploy/scopewright target/deploy/scopewright-launch target/deploy/sw_worker deploy/scopewright.desktop deploy/scopewright.svg LICENSE-MIT LICENSE-APACHE target/deploy/release/
    cp -r skills target/deploy/release/
    target/deploy/release/scopewright self install --local

# cargo puts it in ~/.cargo/bin (%USERPROFILE%\.cargo\bin on Windows), which rustup's installer adds to PATH. The
# installers with kept releases on macOS and Windows are PLAT-5's packages.
# Build scopewright and put it on PATH once, with the worker beside it that runs scripts and decoders
[macos]
[windows]
install:
    cargo install --locked --path crates/product/scopewright
    cargo install --locked --path crates/product/sw_worker

# The app looks for module programs in ~/Scopewright/modules, each in a folder of its own with the file that describes it. It
# asks before it starts one, and asks again after a new build. An old program goes first, as a running one cannot be written,
# with its signature, which does not fit the new one.
# Build the module for Raman spectra and put it into the folder of modules
[unix]
raman-module modules=(home_directory() / "Scopewright" / "modules"):
    cargo build --profile deploy --locked -p sw_raman
    mkdir -p "{{ modules }}/raman"
    rm -f "{{ modules }}/raman/sw_raman" "{{ modules }}/raman/sw_raman.minisig"
    cp target/deploy/sw_raman "{{ modules }}/raman/sw_raman"
    "{{ modules }}/raman/sw_raman" --shape

# It captures nothing by itself: the README of sw_capture_helper says how the program with the rights is installed.
# Build the module for live traffic and put it into the folder of modules
[unix]
traffic-module modules=(home_directory() / "Scopewright" / "modules"):
    cargo build --profile deploy --locked -p sw_capture_module
    mkdir -p "{{ modules }}/traffic"
    rm -f "{{ modules }}/traffic/sw_capture_module" "{{ modules }}/traffic/sw_capture_module.minisig"
    cp target/deploy/sw_capture_module "{{ modules }}/traffic/sw_capture_module"
    "{{ modules }}/traffic/sw_capture_module" --shape

# A module program signed so starts in the app without a question (DATA-23). The signature lies beside it, PROGRAM.minisig,
# and is made over a text that names the module, its version, TARGET and the hashes of the program and its .shape file.
# TARGET is the system the program is for, such as macos-aarch64. minisign gets the release key from the KeePassXC
# database at SCOPEWRIGHT_RELEASE_KDBX, as release-sign does, through a pipe and never a file. The person types both
# passwords. It refuses on a PC that runs nightlies.
# Sign the module program PROGRAM with the release key
[unix]
module-sign program target=(os() + "-" + arch()):
    #!/usr/bin/env bash
    set -euo pipefail
    deploy/check-signing-pc.sh
    program={{ quote(program) }}
    : "${SCOPEWRIGHT_RELEASE_KDBX:?names the KeePassXC database with the release key}"
    for tool in minisign keepassxc-cli; do
        command -v "$tool" > /dev/null || { echo "$tool is not installed" >&2; exit 1; }
    done
    work=$(mktemp -d)
    trap 'rm -f "$work/text" "$work/signature"; rmdir "$work"' EXIT
    cargo run --quiet --locked -p sw_programs --example module_text -- "$program" {{ quote(target) }} > "$work/text"
    cat "$work/text"
    minisign -S -m "$work/text" -x "$work/signature" -t "scopewright module" \
        -s <(keepassxc-cli attachment-export --stdout "$SCOPEWRIGHT_RELEASE_KDBX" "Scopewright signing key" scopewright.key < /dev/tty)
    minisign -V -m "$work/text" -x "$work/signature" -p deploy/release-keys/release.pub
    cp "$work/signature" "$program.minisig"

# The list names each program by the hash of its files, with REASON and today's date, and has the next number (DATA-23). It is
# written with its signature to deploy/withdrawn-modules, whose README has the steps after it. The key comes as for module-sign.
# It refuses on a PC that runs nightlies.
# Write and sign the list that withdraws the module PROGRAMS for REASON
[unix]
[positional-arguments]
module-withdraw reason +programs:
    #!/usr/bin/env bash
    set -euo pipefail
    deploy/check-signing-pc.sh
    : "${SCOPEWRIGHT_RELEASE_KDBX:?names the KeePassXC database with the release key}"
    for tool in minisign keepassxc-cli; do
        command -v "$tool" > /dev/null || { echo "$tool is not installed" >&2; exit 1; }
    done
    list=deploy/withdrawn-modules/list.txt
    keys=deploy/release-keys
    # the next list keeps what the last one names, so the last one must be a signed one
    if [[ -e $list || -e $list.minisig ]]; then
        minisign -V -q -m "$list" -x "$list.minisig" -p "$keys/release.pub" ||
            minisign -V -q -m "$list" -x "$list.minisig" -p "$keys/backup.pub" ||
            { echo "the signature of $list does not fit: take both files from the last commit" >&2; exit 1; }
    fi
    work=$(mktemp -d)
    trap 'rm -f "$work/list" "$work/signature"; rmdir "$work"' EXIT
    cargo run --quiet --locked -p sw_programs --example withdrawn_modules -- "$list" "$(date -u +%F)" "$@" > "$work/list"
    cat "$work/list"
    minisign -S -m "$work/list" -x "$work/signature" -t "scopewright withdrawn modules" \
        -s <(keepassxc-cli attachment-export --stdout "$SCOPEWRIGHT_RELEASE_KDBX" "Scopewright signing key" scopewright.key < /dev/tty)
    minisign -V -m "$work/list" -x "$work/signature" -p "$keys/release.pub"
    cp "$work/list" "$list"
    cp "$work/signature" "$list.minisig"

# Signs the manifest of CHANNEL, stable or beta, anew with the committed list in it, for the same release (DATA-23). It asks
# before it publishes. FLAGS go to `ve-release attach`, such as `--dry-run`. It refuses on a PC that runs nightlies.
# Send the list of withdrawn modules to everybody who follows CHANNEL
withdrawn-send channel *flags: && (_withdrawn-send channel flags)
    deploy/check-signing-pc.sh
    git diff --quiet HEAD -- deploy/withdrawn-modules
    git ls-files --error-unmatch deploy/withdrawn-modules/list.txt deploy/withdrawn-modules/list.txt.minisig

_withdrawn-send channel flags: _release-tools
    target/release-tools/bin/ve-release attach --app scopewright --repo romixlab/scopewright --channel {{ channel }} --keys deploy/release-keys --key-database-env SCOPEWRIGHT_RELEASE_KDBX --key-entry "Scopewright signing key" --key-attachment scopewright.key {{ flags }} withdrawn-modules=deploy/withdrawn-modules/list.txt withdrawn-modules.minisig=deploy/withdrawn-modules/list.txt.minisig

# Bring this PC up to main: pull, install, check the version against HEAD
deploy:
    test -z "$(git status --porcelain)" || { echo "local changes, refusing to deploy:"; git status --short; exit 1; }
    git pull --ff-only
    just install
    scopewright --version | grep -q "$(git rev-parse --short HEAD)"
