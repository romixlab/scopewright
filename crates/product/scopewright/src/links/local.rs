//! Whether a file that a link names lies on this PC: what its path alone does not tell, such as a folder or a drive that stands
//! for a server.

use std::path::Path;
use sw_api::sw_api_types::ProjectId;
use sw_commands::Commands;

/// Why a file on a network is not opened.
const NETWORK: &str =
    "The file that the link names lies on another computer, or behind a program that stands for a disk. Open it yourself if you know it";

/// Checks that `file` is a file of this PC that holds `project`. It touches the disk, so it runs after the person agreed.
///
/// # Errors
///
/// Why it is not opened, in words.
pub(super) fn check(file: &Path, project: ProjectId) -> Result<(), String> {
    // before anything touches it: a folder that a server stands behind may hang
    check_place(file)?;
    let whole = std::fs::canonicalize(file).map_err(|why| format!("The file that the link names was not found: {why}"))?;
    check_place(&whole)?;
    let about = std::fs::metadata(&whole).map_err(|why| format!("The file that the link names was not read: {why}"))?;
    if !about.is_file() {
        return Err("What the link names is no file".to_owned());
    }
    match Commands::project_file(&[whole], project) {
        Some(_) => Ok(()),
        None => Err("The file that the link names is not its project".to_owned()),
    }
}

/// Refuses a path below a folder that a server stands behind.
#[cfg(target_os = "linux")]
fn check_place(file: &Path) -> Result<(), String> {
    use std::io::Read as _;
    let mut mounts = String::new();
    // one that cannot be read, or is cut, refuses: the check cannot be made
    let table = std::fs::File::open("/proc/self/mountinfo").map_err(|why| format!("The file's disk is not known: {why}"))?;
    table
        .take(mounts::TABLE_BYTES_MAX)
        .read_to_string(&mut mounts)
        .map_err(|why| format!("The file's disk is not known: {why}"))?;
    match mounts::kind_at(&mounts, file) {
        Some(kind) if mounts::is_local(kind) => Ok(()),
        _ => Err(NETWORK.to_owned()),
    }
}

/// Refuses a path on a disk that the system does not call local.
#[cfg(target_os = "macos")]
fn check_place(file: &Path) -> Result<(), String> {
    /// `MNT_LOCAL` of `sys/mount.h`.
    const LOCAL: u32 = 0x1000;
    // the nearest folder that is there: the file itself may be gone
    let about = file.ancestors().find_map(|folder| rustix::fs::statfs(folder).ok());
    match about {
        Some(about) if about.f_flags & LOCAL != 0 => Ok(()),
        _ => Err(NETWORK.to_owned()),
    }
}

/// Refuses the whole path of a file on a server, which a drive letter may stand for.
#[cfg(windows)]
fn check_place(file: &Path) -> Result<(), String> {
    use std::path::{Component, Prefix};
    let prefix = file.components().next();
    match prefix {
        Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => Ok(()),
        _ => Err(NETWORK.to_owned()),
    }
}

/// A system whose disks are not known: no file of a link is opened there.
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn check_place(_file: &Path) -> Result<(), String> {
    Err(NETWORK.to_owned())
}

/// The table of mounts of Linux, `/proc/self/mountinfo`.
#[cfg(target_os = "linux")]
mod mounts {
    use std::borrow::Cow;
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt as _;
    use std::path::Path;

    /// Most of the table that is read, in bytes.
    pub(super) const TABLE_BYTES_MAX: u64 = 4 << 20;

    /// The file systems that lie on another computer, or that only stand for one until they are used.
    const REMOTE: [&str; 19] = [
        "9p",
        "afs",
        "autofs",
        "beegfs",
        "ceph",
        "cifs",
        "coda",
        "davfs",
        "gfs2",
        "glusterfs",
        "lustre",
        "ncpfs",
        "nfs",
        "nfs4",
        "ocfs2",
        "orangefs",
        "smb3",
        "smbfs",
        "sshfs",
    ];

    /// The programs that stand for a disk (FUSE) and have their files on this PC. Any other may lead anywhere.
    const LOCAL_PROGRAMS: [&str; 9] = [
        "fuse.bindfs",
        "fuse.cryfs",
        "fuse.encfs",
        "fuse.exfat",
        "fuse.gocryptfs",
        "fuse.mergerfs",
        "fuse.ntfs-3g",
        "fuse.portal",
        "fuse.veracrypt",
    ];

    /// Whether files of the file system `kind` lie on this PC.
    pub(super) fn is_local(kind: &str) -> bool {
        let is_program = kind == "fuse" || kind.starts_with("fuse.");
        if is_program {
            LOCAL_PROGRAMS.contains(&kind)
        } else {
            !REMOTE.contains(&kind)
        }
    }

    /// The file system that `file` lies on by `table`: that of the nearest folder above it, the last one mounted there.
    pub(super) fn kind_at<'t>(table: &'t str, file: &Path) -> Option<&'t str> {
        let mut nearest: Option<(usize, &str)> = None;
        for (folder, kind) in table.lines().filter_map(mount) {
            let folder = Path::new(OsStr::from_bytes(&folder));
            let depth = folder.components().count();
            if file.starts_with(folder) && nearest.is_none_or(|(deepest, _)| depth >= deepest) {
                nearest = Some((depth, kind));
            }
        }
        nearest.map(|(_, kind)| kind)
    }

    /// The folder and the file system of a line: `36 35 98:0 / /mnt rw - nfs server:/x rw`.
    fn mount(line: &str) -> Option<(Cow<'_, [u8]>, &str)> {
        let (place, source) = line.split_once(" - ")?;
        Some((unescaped(place.split(' ').nth(4)?), source.split(' ').next()?))
    }

    /// `text` with its `\040` as the bytes they stand for: a space, a tab, a new line and a backslash are written so.
    fn unescaped(text: &str) -> Cow<'_, [u8]> {
        if !text.contains('\\') {
            return Cow::Borrowed(text.as_bytes());
        }
        let mut bytes = Vec::with_capacity(text.len());
        let mut rest = text.as_bytes();
        while let Some((first, after)) = rest.split_first() {
            let coded = after.get(..3).filter(|_| *first == b'\\');
            let byte = coded.and_then(|digits| u8::from_str_radix(std::str::from_utf8(digits).ok()?, 8).ok());
            bytes.push(byte.unwrap_or(*first));
            rest = byte.and_then(|_| after.get(3..)).unwrap_or(after);
        }
        Cow::Owned(bytes)
    }

    #[cfg(test)]
    mod tests {
        use super::{is_local, kind_at};
        use std::path::Path;

        const TABLE: &str = "\
22 1 259:2 / / rw,relatime shared:1 - ext4 /dev/nvme0n1p2 rw
30 22 0:26 / /home/ann/bench\\040files rw,nosuid shared:9 - nfs4 box:/bench rw
31 22 0:27 / /mnt/a rw - autofs systemd-1 rw
32 31 0:28 / /mnt/a rw - xfs /dev/sdb1 rw
33 22 0:29 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw
a line that is none
";

        #[test]
        fn a_file_lies_on_the_nearest_mount_the_last_of_two() {
            let kind = |file: &str| kind_at(TABLE, Path::new(file));
            assert_eq!(kind("/home/ann/a.wwt"), Some("ext4"));
            assert_eq!(kind("/home/ann/bench files/a.wwt"), Some("nfs4"), "a space is written \\040");
            assert_eq!(kind("/home/ann/bench files 2/a.wwt"), Some("ext4"), "a folder is matched whole");
            assert_eq!(kind("/mnt/a/x.wwt"), Some("xfs"), "mounted over the other");
            assert_eq!(kind_at("", Path::new("/a.wwt")), None);
        }

        #[test]
        fn servers_and_unknown_programs_are_not_local() {
            for kind in ["ext4", "btrfs", "xfs", "tmpfs", "zfs", "overlay", "fuseblk", "fuse.gocryptfs"] {
                assert!(is_local(kind), "{kind}");
            }
            for kind in [
                "nfs",
                "nfs4",
                "cifs",
                "smb3",
                "9p",
                "autofs",
                "fuse",
                "fuse.sshfs",
                "fuse.gvfsd-fuse",
                "fuse.rclone",
            ] {
                assert!(!is_local(kind), "{kind}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::check;
    use sw_api::sw_api_types::ProjectId;

    #[test]
    fn a_folder_and_a_file_that_is_no_project_are_refused() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let folder = root.path().join("a.wwt");
        std::fs::create_dir(&folder).expect("made");
        assert!(check(&folder, ProjectId([1; 16])).is_err());
        let text = root.path().join("b.wwt");
        std::fs::write(&text, "no project").expect("written");
        assert!(check(&text, ProjectId([1; 16])).is_err());
        assert!(check(&root.path().join("c.wwt"), ProjectId([1; 16])).is_err(), "it is not there");
    }
}
