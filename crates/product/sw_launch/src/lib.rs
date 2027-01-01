//! The launcher of an installed Scopewright: which program it starts and which arguments make a command-line start.
//!
//! The binary `scopewright-launch` runs [`LAUNCHER`]. A release package carries it beside the app's program; the
//! install places it as `scopewright` on `PATH` (Linux) or as `Scopewright.exe` in the install folder (Windows).

/// The exit code of a run that ended as its desktop did: a logout, or a display server that ended (PLAT-85).
pub const DESKTOP_ENDED: u8 = 69;

/// Scopewright's launcher: the app's program in each release folder, and the first arguments of a command-line
/// start, which run on the launcher's console and do not count as a start of a release on trial. A graphical start
/// runs the app as the launcher's child and watches it: an end other than 0, [`DESKTOP_ENDED`] or a stop asked for leaves a crash note.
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
        "call",
        "config",
        "check",
        "script",
        "chart",
        "export",
        "guide",
        "self",
        "--self-check",
    ],
    trial_starts_max: ve_launch::trial::TRIAL_STARTS_MAX_DEFAULT,
    // a graphical run ends with 0, with this or, on an error, 1: no other code is on purpose
    exit_codes: &[DESKTOP_ENDED],
    watch: ve_launch::Watch::DEFAULT,
};

/// The launcher's file in each release folder.
pub const LAUNCHER_FILE: &str = if cfg!(windows) {
    "scopewright-launch.exe"
} else {
    "scopewright-launch"
};

#[cfg(test)]
mod tests {
    use super::{DESKTOP_ENDED, LAUNCHER};
    use ve_launch::Verdict;
    use ve_launch::crash::Ended;

    #[test]
    fn a_run_that_ended_with_its_desktop_leaves_no_crash_note_a_panic_and_a_signal_do() {
        let verdict = |ended| LAUNCHER.verdict(ended, false);
        assert_eq!(verdict(Ended::Code(DESKTOP_ENDED.into())), Verdict::Quit);
        assert_eq!(verdict(Ended::Code(101)), Verdict::Crash, "a panic");
        assert_eq!(verdict(Ended::Code(1)), Verdict::Crash, "an error");
        assert_eq!(verdict(Ended::Signal(6)), Verdict::Crash, "an abort");
        assert_eq!(verdict(Ended::Signal(11)), Verdict::Crash, "a fault");
    }
}
