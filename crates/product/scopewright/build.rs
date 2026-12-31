//! Sets `GIT_SHA` (short, `-dirty` with changes), `GIT_COMMIT_UNIX` and `BUILD_TIME` (the commit's own time, not the
//! clock) for `scopewright --version` and the build badge, so a build traces back to its commit. All fall back
//! to `unknown` (no commit time) without git.
//!
//! Worktree-safe: the paths watched come from `git rev-parse` (`--git-dir` for this worktree's `HEAD` and index,
//! `--git-common-dir` for the branch ref and `packed-refs`), never the fixed `.git/HEAD`, which is missing in a
//! worktree and would make build.rs stale on every build. Missing paths are not watched for the same reason.
//!
//! Also sets `SW_RELEASE_KEY` and `SW_BACKUP_KEY`, the key lines of `deploy/release-keys/{release,backup}.pub`, when
//! both files are there (PLAT-48): a build without them never checks for updates. With `nightly.pub` beside them it sets
//! `SW_NIGHTLY_KEY` too (PLAT-84): without that file the build has no nightly channel.
//!
//! Writes `withdrawn.rs` to `OUT_DIR`: the texts of `deploy/withdrawn-modules/{list.txt,list.txt.minisig}`, the signed list of
//! withdrawn module programs (DATA-23), or `None` where there is none yet.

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
    release_keys();
    withdrawn_modules();
}

/// The list of withdrawn module programs and its signature, as an expression that `main.rs` includes; the folder is watched.
/// The app checks the signature: a list without one is a build that a test refuses.
fn withdrawn_modules() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/withdrawn-modules");
    watch_if_there(&dir.to_string_lossy());
    let (list, signature) = (dir.join("list.txt"), dir.join("list.txt.minisig"));
    let texts = if list.is_file() && signature.is_file() {
        format!("Some((include_str!({list:?}), include_str!({signature:?})))")
    } else {
        "None".to_owned()
    };
    let out = std::env::var_os("OUT_DIR").expect("cargo names the folder");
    std::fs::write(std::path::Path::new(&out).join("withdrawn.rs"), texts).expect("the folder of the build is written");
}

/// The release keys' lines, when both files are there; their folder is watched, so adding them rebuilds.
fn release_keys() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/release-keys");
    watch_if_there(&dir.to_string_lossy());
    let key = |name: &str| {
        let text = std::fs::read_to_string(dir.join(name)).ok()?;
        // a minisign.pub file: an untrusted comment line, then the key in base64
        text.lines().map(str::trim).filter(|line| !line.is_empty()).last().map(str::to_owned)
    };
    if let (Some(release), Some(backup)) = (key("release.pub"), key("backup.pub")) {
        println!("cargo:rustc-env=SW_RELEASE_KEY={release}");
        println!("cargo:rustc-env=SW_BACKUP_KEY={backup}");
        if let Some(nightly) = key("nightly.pub") {
            println!("cargo:rustc-env=SW_NIGHTLY_KEY={nightly}");
        }
    }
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
