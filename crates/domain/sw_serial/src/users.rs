//! Who has a serial port, and what gives this user the right to open one, as far as a Unix system tells.

use std::fs;
use std::io::Read as _;
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use ww_si::Count;
use ww_si::units::Byte;

/// The most of a file of the system that is read.
const FILE_MAX: Count<Byte, u64> = Count::new(1024 * 1024);

/// The most processes looked at.
const PROCESSES_MAX: usize = 65_536;

/// The most open files looked at of one process.
const OPEN_FILES_MAX: usize = 65_536;

/// The program of another process that has the port at `path` open, as Linux tells of the processes of this user.
pub(crate) fn user_of(path: &Path) -> Option<String> {
    user_in(Path::new("/proc"), path, std::process::id())
}

/// [user_of] with the processes listed in `processes`, this one being `own`.
fn user_in(processes: &Path, path: &Path, own: u32) -> Option<String> {
    let device = fs::canonicalize(path).ok()?;
    let has_it = |process: &Path| {
        let files = fs::read_dir(process.join("fd")).ok()?.take(OPEN_FILES_MAX);
        let mut targets = files.filter_map(|file| fs::read_link(file.ok()?.path()).ok());
        targets.any(|target| target == device).then_some(())
    };
    for process in fs::read_dir(processes).ok()?.take(PROCESSES_MAX) {
        let Ok(process) = process else { continue };
        let id = process.file_name().to_str().and_then(|name| name.parse::<u32>().ok());
        if id.is_none_or(|id| id == own) || has_it(&process.path()).is_none() {
            continue;
        }
        let name = text(&process.path().join("comm")).map(|name| name.trim().to_owned());
        return Some(name.filter(|name| !name.is_empty()).unwrap_or_else(|| "another program".to_owned()));
    }
    None
}

/// What this user lacks to open the port at `path`: the group that may, or a rule of the system.
pub(crate) fn missing_rights(path: &Path) -> String {
    let group = fs::metadata(path).ok().filter(|port| port.mode() & 0o060 == 0o060).map(|port| port.gid());
    let groups = text(Path::new("/etc/group")).unwrap_or_default();
    rights_text(group.and_then(|group| group_name(&groups, group)))
}

/// The sentence for a port that members of `group` may open. An error of a device carries 64 bytes of text.
fn rights_text(group: Option<&str>) -> String {
    match group.filter(|group| *group != "root" && *group != "wheel") {
        Some(group) => format!("no rights: join the group {group}, then log in again"),
        None => "no rights: a udev rule has to let this user open it".to_owned(),
    }
}

/// The name of the group `id` in `groups`, the text of `/etc/group`.
fn group_name(groups: &str, id: u32) -> Option<&str> {
    groups.lines().find_map(|line| {
        let mut fields = line.split(':');
        let name = fields.next()?;
        (fields.nth(1)?.parse() == Ok(id)).then_some(name)
    })
}

/// The text of the file at `path`, up to [FILE_MAX].
fn text(path: &Path) -> Option<String> {
    let mut text = String::new();
    fs::File::open(path).ok()?.take(FILE_MAX.get()).read_to_string(&mut text).ok()?;
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn the_program_that_has_a_port_is_named() {
        let root = tempfile::tempdir().expect("a scratch folder");
        let (port, other) = (root.path().join("ttyUSB0"), root.path().join("ttyUSB1"));
        fs::write(&port, "").expect("written");
        fs::write(&other, "").expect("written");
        let processes = root.path().join("proc");
        for (id, name, target) in [(10, "me", &port), (11, "bash", &other), (12, "picocom", &port)] {
            let files = processes.join(id.to_string()).join("fd");
            fs::create_dir_all(&files).expect("made");
            fs::write(files.with_file_name("comm"), format!("{name}\n")).expect("written");
            symlink(target, files.join("3")).expect("linked");
        }
        fs::create_dir_all(processes.join("sys")).expect("made");
        assert_eq!(user_in(&processes, &port, 10).as_deref(), Some("picocom"), "this app's own files do not count");
        assert_eq!(user_in(&processes, &port, 12).as_deref(), Some("me"));
        assert_eq!(user_in(&processes, &root.path().join("ttyUSB2"), 10), None);
    }

    #[test]
    fn a_port_without_rights_names_the_group() {
        let groups = "root:x:0:\nuucp:x:986:ann\ndialout:x:20:\n";
        assert_eq!(group_name(groups, 986), Some("uucp"));
        assert_eq!(group_name(groups, 20), Some("dialout"));
        assert_eq!(group_name(groups, 98), None);
        assert_eq!(rights_text(Some("uucp")), "no rights: join the group uucp, then log in again");
        assert!(rights_text(Some("root")).contains("udev rule"), "nobody joins root to use a port");
        assert!(rights_text(None).len() <= ww_api::ww_error::DETAIL_TEXT_BYTES_MAX);
    }
}
