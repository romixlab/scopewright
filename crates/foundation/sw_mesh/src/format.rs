//! The formats of mesh files, and how a file shows which it has.

use core::fmt;

/// The first bytes of a GLB file.
pub(crate) const GLB_MAGIC: &[u8] = b"glTF";

/// The bytes before the first triangle of a binary STL file: 80 of anything, then the number of triangles.
pub(crate) const STL_HEAD_LEN: usize = 84;
/// The bytes of a triangle there: its normal, its corners, and two that programs use as they like.
pub(crate) const STL_TRIANGLE_LEN: usize = 50;
/// The bytes in which a text STL file must have its first facet or its end.
const START_LEN: usize = 1024;

/// A format of mesh files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Format {
    /// STL, binary or text.
    Stl,
    /// glTF, as text or packed into one file (GLB).
    Gltf,
    /// OBJ of Wavefront.
    Obj,
    /// 3MF, which slicers write.
    ThreeMf,
    /// COLLADA, also called DAE.
    Collada,
}

impl Format {
    /// All of them.
    pub const ALL: [Self; 5] = [Self::Stl, Self::Gltf, Self::Obj, Self::ThreeMf, Self::Collada];

    /// The ends of the names of its files, in small letters.
    #[must_use]
    pub const fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Stl => &["stl"],
            Self::Gltf => &["glb", "gltf"],
            Self::Obj => &["obj"],
            Self::ThreeMf => &["3mf"],
            Self::Collada => &["dae"],
        }
    }

    /// The format of a file by the end of its name alone; none for another ending.
    #[must_use]
    pub fn of_name(name: &str) -> Option<Self> {
        let (_, ending) = name.rsplit_once('.')?;
        let has = |format: &Self| format.extensions().iter().any(|known| ending.eq_ignore_ascii_case(known));
        Self::ALL.into_iter().find(has)
    }

    /// The format of a file by the end of its name, else by its first bytes; none for another file.
    #[must_use]
    pub fn of(name: &str, bytes: &[u8]) -> Option<Self> {
        Self::of_name(name).or_else(|| {
            if bytes.starts_with(GLB_MAGIC) {
                Some(Self::Gltf)
            } else if is_stl_text(bytes) || is_stl_binary(bytes) {
                Some(Self::Stl)
            } else if is_collada(bytes) {
                Some(Self::Collada)
            } else {
                None
            }
        })
    }
}

impl fmt::Display for Format {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Stl => "STL",
            Self::Gltf => "glTF",
            Self::Obj => "OBJ",
            Self::ThreeMf => "3MF",
            Self::Collada => "COLLADA",
        })
    }
}

/// Whether the file is STL in text. A binary file may begin with `solid` too, so its length counts first.
pub(crate) fn is_stl_text(bytes: &[u8]) -> bool {
    let start = bytes.trim_ascii_start();
    let start = start.get(..START_LEN).unwrap_or(start).to_ascii_lowercase();
    let has = |word: &[u8]| start.windows(word.len()).any(|there| there == word);
    start.starts_with(b"solid") && stl_len(bytes) != Some(bytes.len() as u64) && (has(b"facet") || has(b"endsolid"))
}

/// Whether the bytes are as long as a binary STL file with their head says.
fn is_stl_binary(bytes: &[u8]) -> bool {
    stl_len(bytes) == Some(bytes.len() as u64)
}

/// The length a binary STL file says it has.
pub(crate) fn stl_len(bytes: &[u8]) -> Option<u64> {
    let triangles = u32::from_le_bytes(*bytes.get(STL_HEAD_LEN - 4..)?.first_chunk()?);
    Some(STL_HEAD_LEN as u64 + u64::from(triangles) * STL_TRIANGLE_LEN as u64)
}

/// Whether a file begins as COLLADA does.
fn is_collada(bytes: &[u8]) -> bool {
    let start = bytes.get(..bytes.len().min(1024)).unwrap_or_default();
    start.windows(8).any(|word| word == b"<COLLADA")
}
