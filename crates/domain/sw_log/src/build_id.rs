//! The build id of a firmware as a name for its file.

use std::fmt;
use ww_log::MAX_BUILD_ID_LEN;

/// What a firmware file in a folder of such files ends in.
const ENDING: &str = "elf";

/// The build id of a firmware: what the linker wrote into the file and the device tells.
///
/// It comes from a device, so it never names a file as it came: only its hex digits do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildId(Vec<u8>);

impl BuildId {
    /// The build id `bytes`; `None` when there is none, or more than a device may tell.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        let is_one = !bytes.is_empty() && bytes.len() <= usize::from(MAX_BUILD_ID_LEN.get());
        is_one.then(|| Self(bytes.to_vec()))
    }

    /// Whether it is the build id `bytes`.
    pub fn is(&self, bytes: &[u8]) -> bool {
        self.0 == bytes
    }

    /// The name of its file in a folder of firmware files: the hex digits and `.elf`.
    pub fn file_name(&self) -> String {
        format!("{self}.{ENDING}")
    }
}

/// The lowercase hex digits, two for each byte.
impl fmt::Display for BuildId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

#[cfg(test)]
mod tests {
    use super::BuildId;

    #[test]
    fn a_build_id_names_its_file_by_its_hex_digits() {
        let id = BuildId::of(&[0, 0xab, 7]).expect("a build id");
        assert_eq!(id.file_name(), "00ab07.elf");
    }

    #[test]
    fn what_a_device_tells_is_never_a_path() {
        for told in [&b"../../etc/passwd"[..], b"/x", b"C:\\x", &[0xff; 32]] {
            let name = BuildId::of(told).expect("short enough").file_name();
            let digits = name.strip_suffix(".elf").expect("the ending");
            assert!(digits.bytes().all(|digit| digit.is_ascii_hexdigit()), "{name}");
        }
    }

    #[test]
    fn none_and_one_too_long_are_no_build_ids() {
        assert_eq!(BuildId::of(&[]), None);
        assert_eq!(BuildId::of(&[1; 33]), None);
    }
}
