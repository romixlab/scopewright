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

# Re-render the window icon from deploy/scopewright.svg
icon:
    rsvg-convert -w 256 -h 256 deploy/scopewright.svg -o crates/product/scopewright/assets/icon_256.png

# Build and put scopewright on PATH once: binkeep's kept releases where it is installed, else cargo install
install:
    cargo build --profile deploy --locked
    if command -v binkeep >/dev/null; then binkeep list put scopewright deploy/binkeep.toml && binkeep install scopewright target/deploy; else cargo install --locked --path crates/product/scopewright; fi

# The launcher entry and its icon for the desktop (once per PC)
launcher:
    install -Dm644 deploy/scopewright.svg ~/.local/share/icons/hicolor/scalable/apps/scopewright.svg
    install -Dm644 deploy/scopewright.desktop ~/.local/share/applications/scopewright.desktop

# Bring this PC up to main: pull, install, check the version against HEAD
deploy:
    test -z "$(git status --porcelain)" || { echo "local changes, refusing to deploy:"; git status --short; exit 1; }
    git pull --ff-only
    just install
    scopewright --version | grep -q "$(git rev-parse --short HEAD)"
