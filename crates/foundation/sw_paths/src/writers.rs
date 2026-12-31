//! Whether other people of this PC could put a file into a folder, or another folder in its place.

use std::io;
use std::path::Path;

/// Whether only this person and the system itself can change what lies in `folder`, which may be a link to it.
///
/// The folders above count too: who can write there can put another folder in its place. Windows keeps rights that are not
/// read here, so there only the folders count that it keeps from others by itself: those in the person's profile, in Program
/// Files, and the ones of Windows that stand on every PATH.
///
/// # Errors
///
/// What the disk says, also where there is no such folder.
pub fn is_kept_from_others(folder: &Path) -> io::Result<bool> {
    is_kept(&std::fs::canonicalize(folder)?)
}

/// [is_kept_from_others] of the folder `real`, which leads through no link.
#[cfg(unix)]
fn is_kept(real: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt as _;

    /// The right to write, of the group and of others.
    const OTHERS_WRITE: u32 = 0o022;
    /// In such a folder nobody moves or removes what belongs to somebody else.
    const STICKY: u32 = 0o1000;
    /// The user the system itself runs as.
    const ROOT: u32 = 0;

    let me = rustix::process::geteuid().as_raw();
    for above in real.ancestors() {
        let about = std::fs::metadata(above)?;
        let is_ours = [me, ROOT].contains(&about.uid());
        let is_open = about.mode() & OTHERS_WRITE != 0;
        // it keeps the folder below where it is, and says nothing of new files in it
        let holds_below = above != real && about.mode() & STICKY != 0;
        if !is_ours || (is_open && !holds_below) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// [is_kept_from_others] of the folder `real`, which leads through no link.
#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "other systems read the disk for it")]
fn is_kept(real: &Path) -> io::Result<bool> {
    /// The variables of the folders in which only the person or an administrator writes.
    const KEPT: [&str; 3] = ["USERPROFILE", "ProgramFiles", "ProgramFiles(x86)"];
    /// The folders of Windows itself that stand on every PATH. Others in it are open to every user.
    const SYSTEM: [&str; 5] = [
        "",
        "System32",
        "System32\\Wbem",
        "System32\\WindowsPowerShell\\v1.0",
        "System32\\OpenSSH",
    ];

    let known = |name: &str| std::fs::canonicalize(std::env::var_os(name)?).ok();
    let is_kept = KEPT.into_iter().filter_map(known).any(|kept| real.starts_with(kept));
    let is_system = known("SystemRoot").is_some_and(|root| SYSTEM.iter().any(|inner| real == root.join(inner)));
    Ok(is_kept || is_system)
}

/// Whether others can write to the folder is not known on this system, so none counts.
#[cfg(not(any(unix, windows)))]
#[expect(clippy::unnecessary_wraps, reason = "other systems read the disk for it")]
const fn is_kept(_real: &Path) -> io::Result<bool> {
    Ok(false)
}

#[cfg(all(test, unix))]
mod tests {
    use super::is_kept_from_others;
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt as _;
    use std::path::Path;

    fn set(folder: &Path, mode: u32) {
        std::fs::set_permissions(folder, Permissions::from_mode(mode)).expect("this person's folder");
    }

    #[test]
    fn a_folder_counts_while_no_other_person_can_write_to_it_or_above_it() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let above = root.path().join("above");
        let folder = above.join("bin");
        std::fs::create_dir_all(&folder).expect("a folder of the scratch folder");
        for (of_above, of_folder, is_kept) in [
            (0o755, 0o755, true),
            (0o755, 0o775, false),
            (0o755, 0o757, false),
            // nobody moves the folder out of a sticky one, but everybody may add files to it
            (0o1777, 0o755, true),
            (0o755, 0o1777, false),
            (0o775, 0o755, false),
            (0o777, 0o755, false),
        ] {
            set(&above, of_above);
            set(&folder, of_folder);
            let found = is_kept_from_others(&folder).expect("it is there");
            assert_eq!(found, is_kept, "{of_above:o} above {of_folder:o}");
        }
    }

    #[test]
    fn a_link_is_judged_by_the_folder_it_leads_to() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let (folder, link) = (root.path().join("open"), root.path().join("link"));
        std::fs::create_dir(&folder).expect("a folder of the scratch folder");
        std::os::unix::fs::symlink(&folder, &link).expect("a link");
        set(&folder, 0o755);
        assert!(is_kept_from_others(&link).expect("it is there"));
        set(&folder, 0o777);
        assert!(!is_kept_from_others(&link).expect("it is there"));
        is_kept_from_others(&root.path().join("none")).expect_err("there is none");
    }
}
