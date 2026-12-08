//! Sets `GIT_SHA` (short, `-dirty` with changes), `GIT_COMMIT_UNIX` and `BUILD_TIME` (the commit's own time, not the
//! clock) for `scopewright --version` and the build badge, so a build traces back to its commit. All fall back
//! to `unknown` (no commit time) without git.
//!
//! Worktree-safe: the paths watched come from `git rev-parse` (`--git-dir` for this worktree's `HEAD` and index,
//! `--git-common-dir` for the branch ref and `packed-refs`), never the fixed `.git/HEAD`, which is missing in a
//! worktree and would make build.rs stale on every build. Missing paths are not watched for the same reason.

use std::process::Command;

fn main() {
    let git_dir = git(&["rev-parse", "--git-dir"]).unwrap_or_else(|| ".git".into());
    let common_dir = git(&["rev-parse", "--git-common-dir"]).unwrap_or_else(|| git_dir.clone());
    watch_if_there(&format!("{git_dir}/HEAD"));
    watch_if_there(&format!("{git_dir}/index"));
    // A commit on the branch changes the ref file in the common dir (or packed-refs), not HEAD.
    if let Ok(head) = std::fs::read_to_string(format!("{git_dir}/HEAD"))
        && let Some(r) = head.trim().strip_prefix("ref: ")
    {
        watch_if_there(&format!("{common_dir}/{r}"));
    }
    watch_if_there(&format!("{common_dir}/packed-refs"));
    println!("cargo:rustc-env=GIT_SHA={}", git_sha());
    let commit = git(&["log", "-1", "--format=%ct"]).and_then(|s| s.parse::<i64>().ok());
    if let Some(secs) = commit {
        println!("cargo:rustc-env=GIT_COMMIT_UNIX={secs}");
    }
    let time = commit.map_or_else(|| "unknown".to_owned(), utc);
    println!("cargo:rustc-env=BUILD_TIME={time}");
}

/// `rerun-if-changed` on a missing path makes cargo call build.rs stale on every build.
fn watch_if_there(path: &str) {
    if std::path::Path::new(path).exists() {
        println!("cargo:rerun-if-changed={path}");
    }
}

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn git_sha() -> String {
    let Some(sha) = git(&["rev-parse", "--short", "HEAD"]) else {
        return "unknown".into();
    };
    // `status` refreshes the index first, so a file whose time changed but whose content did not is not dirty.
    match git(&["status", "--porcelain"]) {
        Some(changes) if changes.is_empty() => sha,
        _ => format!("{sha}-dirty"),
    }
}

/// `3 Oct 2026 18:20 UTC` from seconds since 1970, without a date crate (Howard Hinnant's civil date).
fn utc(secs: i64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (days, rest) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let name = usize::try_from(month - 1).ok().and_then(|m| MONTHS.get(m)).copied().unwrap_or("?");
    format!("{day} {name} {year} {:02}:{:02} UTC", rest / 3600, rest % 3600 / 60)
}
