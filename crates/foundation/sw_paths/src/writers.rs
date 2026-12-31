//! Whether other people of this PC could put a file into a folder, or another folder in its place.

use std::io;
use std::path::Path;

/// Whether only this person and the system itself can change what lies in `folder`, which may be a link to it.
///
/// The folders above count too: who can write there can put another folder in its place. A folder that a group can write to
/// counts on Linux where the group is the person's own: of their number and name, with nobody else in it by `/etc/passwd` and
/// `/etc/group`, and no access list on the folder. Members that only a directory service knows are not seen.
///
/// Windows keeps rights that are not read here, so there only the folders count that it keeps from others by itself: those in
/// the person's profile, in Program Files, and the ones of Windows that stand on every PATH.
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
    let me = rustix::process::geteuid().as_raw();
    is_kept_by(real, me, |group| groups::is_only_of(me, group))
}

/// [is_kept] by the person whose number is `me`, where `is_own` says whether a group has nobody but them.
#[cfg(unix)]
fn is_kept_by(real: &Path, me: u32, is_own: impl Fn(u32) -> bool) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt as _;

    /// The right to write, of the group.
    const GROUP_WRITES: u32 = 0o020;
    /// The right to write, of everybody else.
    const OTHERS_WRITE: u32 = 0o002;
    /// In such a folder nobody moves or removes what belongs to somebody else.
    const STICKY: u32 = 0o1000;
    /// The user the system itself runs as.
    const ROOT: u32 = 0;

    for above in real.ancestors() {
        let about = std::fs::metadata(above)?;
        let is_ours = [me, ROOT].contains(&about.uid());
        // with an access list, the right of the group is the most that anybody named there has
        let is_groups_own = || is_own(about.gid()) && !groups::has_access_list(above);
        let is_open = about.mode() & OTHERS_WRITE != 0 || (about.mode() & GROUP_WRITES != 0 && !is_groups_own());
        // it keeps the folder below where it is, and says nothing of new files in it
        let holds_below = above != real && about.mode() & STICKY != 0;
        if !is_ours || (is_open && !holds_below) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The groups of this PC.
#[cfg(target_os = "linux")]
mod groups {
    use std::fs::File;
    use std::io::Read as _;
    use std::path::Path;

    /// The most bytes of `/etc/passwd` or `/etc/group` that are read.
    const BYTES_MAX: u64 = 1 << 20;

    /// Whether nobody but the person `me` is in `group`, which is made for them. Not where that is not known.
    pub(super) fn is_only_of(me: u32, group: u32) -> bool {
        let (Some(people), Some(groups)) = (text("/etc/passwd"), text("/etc/group")) else {
            return false;
        };
        is_only_in(&people, &groups, (me, group))
    }

    /// The text of `file`; `None` where it does not read whole.
    fn text(file: &str) -> Option<String> {
        let mut text = String::new();
        let read = File::open(file).ok()?.take(BYTES_MAX + 1).read_to_string(&mut text).ok()?;
        u64::try_from(read).is_ok_and(|read| read <= BYTES_MAX).then_some(text)
    }

    /// [is_only_of] by the texts `people` of `/etc/passwd` and `groups` of `/etc/group`.
    fn is_only_in(people: &str, groups: &str, (me, group): (u32, u32)) -> bool {
        // NAME:x:USER:GROUP:...
        let person = |line: &str| {
            let mut parts = line.split(':');
            let name = parts.next()?.to_owned();
            let (user, first) = (parts.nth(1)?.parse::<u32>().ok()?, parts.next()?.parse::<u32>().ok()?);
            Some((name, user, first))
        };
        // NAME:x:GROUP:MEMBER,MEMBER
        let members = |line: &str| {
            let mut parts = line.split(':');
            let name = parts.next()?.to_owned();
            let number = parts.nth(1)?.parse::<u32>().ok()?;
            Some((name, number, parts.next().unwrap_or_default().to_owned()))
        };
        let people: Vec<_> = people.lines().filter_map(person).collect();
        let Some((name, ..)) = people.iter().find(|(_, user, _)| *user == me) else {
            return false;
        };
        let mut same = groups.lines().filter_map(members).filter(|(_, number, _)| *number == group).peekable();
        let is_made_for_them = me == group && same.peek().is_some();
        let has_only_them = same.all(|(group, _, members)| group == *name && members.split(',').all(|one| one.is_empty() || one == name));
        let is_first_of_another = people.iter().any(|(_, user, first)| *first == group && *user != me);
        is_made_for_them && has_only_them && !is_first_of_another
    }

    /// Whether `folder` names more people with rights than its mode does, or that is not known.
    pub(super) fn has_access_list(folder: &Path) -> bool {
        use rustix::io::Errno;

        // too short for any list, whose length is not needed
        let read = rustix::fs::getxattr(folder, "system.posix_acl_access", &mut [0_u8; 1]);
        !matches!(read, Err(Errno::NODATA | Errno::NOTSUP))
    }

    #[cfg(test)]
    mod tests {
        use super::is_only_in;

        const PEOPLE: &str = "root:x:0:0::/root:/bin/sh\nann:x:1000:1000:Ann:/home/ann:/bin/sh\nbob:x:1001:1001::/home/bob:/bin/sh\n";

        #[test]
        fn a_group_is_a_persons_own_by_number_name_and_members() {
            let mine = (1000, 1000);
            for (groups, which, is_own) in [
                ("ann:x:1000:\n", mine, true),
                ("ann:x:1000:ann\n", mine, true),
                ("ann:x:1000:bob\n", mine, false),
                ("ann:x:1000:ann,bob\n", mine, false),
                ("staff:x:1000:\n", mine, false),
                ("ann:x:1000:\nstaff:x:1000:bob\n", mine, false),
                ("ann:x:50:\n", (1000, 50), false),
                ("bob:x:1001:\n", (1000, 1001), false),
                ("users:x:100:\n", mine, false),
                ("ann:x:1000:\n", (7, 7), false),
            ] {
                assert_eq!(is_only_in(PEOPLE, groups, which), is_own, "{groups:?} {which:?}");
            }
            let shared = format!("{PEOPLE}eve:x:1002:1000::/home/eve:/bin/sh\n");
            assert!(!is_only_in(&shared, "ann:x:1000:\n", mine), "it is the first group of another person");
        }
    }
}

/// The groups of a system whose people are not listed in a file: none is known to be the person's own.
#[cfg(all(unix, not(target_os = "linux")))]
mod groups {
    use std::path::Path;

    pub(super) const fn is_only_of(_me: u32, _group: u32) -> bool {
        false
    }

    pub(super) const fn has_access_list(_folder: &Path) -> bool {
        true
    }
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
    use super::{is_kept_by, is_kept_from_others};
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
        // the group has other people, whatever this PC says of it
        let is_kept_by_me = |folder: &Path| is_kept_by(&folder.canonicalize()?, rustix::process::geteuid().as_raw(), |_group| false);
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
            let found = is_kept_by_me(&folder).expect("it is there");
            assert_eq!(found, is_kept, "{of_above:o} above {of_folder:o}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_group_of_the_person_alone_may_write_and_nobody_an_access_list_names() {
        /// `user::rwx, user:65533:rwx, group::rwx, mask::rwx, other::r-x`, as the system keeps it: a version, then a tag, the
        /// rights and a number each.
        const LIST: [(u16, u16, u32); 5] = [
            (1, 7, u32::MAX),
            (2, 7, 65533),
            (4, 7, u32::MAX),
            (16, 7, u32::MAX),
            (32, 5, u32::MAX),
        ];

        let root = tempfile::tempdir().expect("a scratch folder");
        let folder = root.path().canonicalize().expect("it is there").join("bin");
        std::fs::create_dir(&folder).expect("a folder of the scratch folder");
        let is_kept = || is_kept_by(&folder, rustix::process::geteuid().as_raw(), |_group| true).expect("it is there");
        for (mode, expected) in [(0o775, true), (0o757, false), (0o777, false)] {
            set(&folder, mode);
            assert_eq!(is_kept(), expected, "{mode:o}");
        }
        set(&folder, 0o775);
        let entry =
            |(tag, rights, number): (u16, u16, u32)| [&tag.to_le_bytes()[..], &rights.to_le_bytes(), &number.to_le_bytes()].concat();
        let list = [2_u32.to_le_bytes().to_vec(), LIST.map(entry).concat()].concat();
        match rustix::fs::setxattr(&folder, "system.posix_acl_access", &list, rustix::fs::XattrFlags::empty()) {
            Ok(()) => assert!(!is_kept(), "somebody else is named in its access list"),
            Err(rustix::io::Errno::NOTSUP) => eprintln!("skipped: the scratch folder's disk keeps no access lists"),
            Err(error) => panic!("the access list is not written: {error}"),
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
