//! What a track of a file is called where a device has a role and a path.

/// The role of the sources that are tracks read from files.
pub const FILE_ROLE: &str = "file";
/// Longest path of a source, as the commands take it.
const PATH_MAX: usize = 128;

/// The path, under [FILE_ROLE], of the track `label` read from `file`: `Packets[dump.pcap]`, the file's name cut where it is too
/// long.
pub fn path_in_file(label: &str, file: &str) -> String {
    let room = PATH_MAX.saturating_sub(label.len() + 2);
    let file = file.get(..file.floor_char_boundary(room)).unwrap_or(file);
    format!("{label}[{file}]")
}
