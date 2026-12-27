//! The launcher of an installed Scopewright: which program it starts and which arguments make a command-line start.
//!
//! The binary `scopewright-launch` runs [`LAUNCHER`]. A release package carries it beside the app's program; the
//! install places it as `scopewright` on `PATH` (Linux) or as `Scopewright.exe` in the install folder (Windows).

/// Scopewright's launcher: the app's program in each release folder, and the first arguments of a command-line
/// start, which run on the launcher's console and do not count as a start of a release on trial. A graphical start
/// runs the app as the launcher's child and watches it: an end other than 0 or a stop asked for leaves a crash note.
pub const LAUNCHER: ve_launch::Launcher<'static> = ve_launch::Launcher {
    name: "scopewright",
    program: if cfg!(windows) { "scopewright.exe" } else { "scopewright" },
    cli: &[
        "--version",
        "-V",
        "--help",
        "-h",
        "help",
        "mcp",
        "config",
        "check",
        "script",
        "chart",
        "export",
        "self",
        "--self-check",
    ],
    trial_starts_max: ve_launch::trial::TRIAL_STARTS_MAX_DEFAULT,
    // a graphical run ends with 0 or, on an error, 1: no other code is on purpose
    exit_codes: &[],
    watch: ve_launch::Watch::DEFAULT,
};

/// The launcher's file in each release folder.
pub const LAUNCHER_FILE: &str = if cfg!(windows) {
    "scopewright-launch.exe"
} else {
    "scopewright-launch"
};
