//! The pictures and films, which Git LFS keeps out of the repository's history.
//!
//! A clone without them has a small pointer in the place of each file. The pointer names the SHA-256 and the size of the
//! file, so the pages can be made and checked without it: only its bytes are missing.

use exact_units::Bytes;

/// A pointer at most. The files themselves are larger.
pub const POINTER_MAX: Bytes<u64> = Bytes::new(1024);

/// The first line of every pointer.
const VERSION: &str = "version https://git-lfs.github.com/spec/v1";

/// What Git LFS writes in the place of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfsPointer {
    /// The SHA-256 of the file, in hex.
    pub sha256: String,
    /// The size of the file.
    pub size: Bytes<u64>,
}

impl LfsPointer {
    /// The pointer that `bytes` are; `None` for a file of its own.
    pub fn of(bytes: &[u8]) -> Option<Self> {
        if bytes.len() as u64 > POINTER_MAX.get() {
            return None;
        }
        let text = std::str::from_utf8(bytes).ok()?;
        let mut lines = text.lines();
        if lines.next() != Some(VERSION) {
            return None;
        }
        let value = |key: &str| lines.clone().find_map(|line| line.strip_prefix(key));
        let sha256 = value("oid sha256:")?;
        let is_hash = sha256.len() == 64 && sha256.bytes().all(|c| c.is_ascii_hexdigit());
        let size = value("size ")?.parse().ok()?;
        is_hash.then(|| Self { sha256: sha256.to_owned(), size: Bytes::new(size) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pointer_names_its_file_and_a_picture_is_none() {
        let hash = "4d7a214614ab2935c943f9e0ff69d22eadbb8f32b1258daaa5e2ca24d17e2393";
        let text = format!("{VERSION}\noid sha256:{hash}\nsize 12345\n");
        let wanted = LfsPointer { sha256: hash.to_owned(), size: Bytes::new(12345) };
        assert_eq!(LfsPointer::of(text.as_bytes()), Some(wanted));
        for other in [
            &b"RIFF\x24\x00\x00\x00WEBP"[..],
            b"",
            format!("{VERSION}\noid sha256:12\nsize 1\n").as_bytes(),
        ] {
            assert_eq!(LfsPointer::of(other), None);
        }
    }
}
