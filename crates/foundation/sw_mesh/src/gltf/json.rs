//! What is read of the JSON of a glTF file. Everything else in it is passed over.

use core::fmt;
use core::marker::PhantomData;
use serde::de::{Error as _, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};

/// Most entries of any list. An entry may take 50 times the memory of its text, so a list ends before the file does.
const ENTRIES_MAX: usize = 1 << 16;

/// A list of at most [`ENTRIES_MAX`].
#[derive(Debug)]
pub(crate) struct List<T>(pub(crate) Vec<T>);

impl<T> Default for List<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, T: Deserialize<'de>> Deserialize<'de> for List<T> {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Entries<T>(PhantomData<T>);

        impl<'de, T: Deserialize<'de>> Visitor<'de> for Entries<T> {
            type Value = Vec<T>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a list")
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut from: A) -> Result<Vec<T>, A::Error> {
                let mut entries = Vec::new();
                while let Some(entry) = from.next_element()? {
                    if entries.len() == ENTRIES_MAX {
                        return Err(A::Error::custom(format_args!("a list of more than {ENTRIES_MAX} entries")));
                    }
                    entries.push(entry);
                }
                Ok(entries)
            }
        }

        from.deserialize_seq(Entries(PhantomData)).map(Self)
    }
}

/// The file.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Root {
    pub(crate) asset: Asset,
    pub(crate) scene: Option<u32>,
    #[serde(default)]
    pub(crate) scenes: List<Scene>,
    #[serde(default)]
    pub(crate) nodes: List<Node>,
    #[serde(default)]
    pub(crate) meshes: List<MeshEntry>,
    #[serde(default)]
    pub(crate) materials: List<Material>,
    #[serde(default)]
    pub(crate) accessors: List<Accessor>,
    #[serde(default)]
    pub(crate) buffer_views: List<BufferView>,
    #[serde(default)]
    pub(crate) buffers: List<Buffer>,
    #[serde(default)]
    pub(crate) animations: List<Something>,
    #[serde(default)]
    pub(crate) extensions_required: List<String>,
}

/// An entry that only has to be there.
#[derive(Debug, Deserialize)]
pub(crate) struct Something {}

#[derive(Debug, Deserialize)]
pub(crate) struct Asset {
    pub(crate) version: String,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Scene {
    #[serde(default)]
    pub(crate) nodes: List<u32>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Node {
    #[serde(default)]
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) children: List<u32>,
    pub(crate) mesh: Option<u32>,
    pub(crate) skin: Option<u32>,
    /// The columns of a matrix, one after another.
    pub(crate) matrix: Option<[f64; 16]>,
    #[serde(default)]
    pub(crate) translation: [f64; 3],
    #[serde(default = "no_turn")]
    pub(crate) rotation: [f64; 4],
    #[serde(default = "no_scale")]
    pub(crate) scale: [f64; 3],
}

const fn no_turn() -> [f64; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

const fn no_scale() -> [f64; 3] {
    [1.0; 3]
}

#[derive(Debug, Deserialize)]
pub(crate) struct MeshEntry {
    #[serde(default)]
    pub(crate) name: String,
    pub(crate) primitives: List<Primitive>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Primitive {
    pub(crate) attributes: Attributes,
    pub(crate) indices: Option<u32>,
    pub(crate) material: Option<u32>,
    #[serde(default = "separate")]
    pub(crate) mode: u32,
    #[serde(default)]
    pub(crate) targets: List<Something>,
}

/// The mode of triangles with three corners each.
const fn separate() -> u32 {
    4
}

#[derive(Debug, Deserialize)]
pub(crate) struct Attributes {
    #[serde(rename = "POSITION")]
    pub(crate) position: Option<u32>,
    #[serde(rename = "NORMAL")]
    pub(crate) normal: Option<u32>,
    #[serde(rename = "COLOR_0")]
    pub(crate) colour: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Material {
    #[serde(default)]
    pub(crate) pbr_metallic_roughness: Surface,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct Surface {
    pub(crate) base_color_factor: [f64; 4],
    pub(crate) base_color_texture: Option<Something>,
}

impl Default for Surface {
    fn default() -> Self {
        Self { base_color_factor: [1.0; 4], base_color_texture: None }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Accessor {
    pub(crate) buffer_view: Option<u32>,
    #[serde(default)]
    pub(crate) byte_offset: u64,
    pub(crate) component_type: u32,
    #[serde(default)]
    pub(crate) normalized: bool,
    #[serde(rename = "count")]
    pub(crate) elements: u64,
    #[serde(rename = "type")]
    pub(crate) shape: String,
    pub(crate) sparse: Option<Box<Sparse>>,
}

/// Elements that differ from those of the buffer view.
#[derive(Debug, Deserialize)]
pub(crate) struct Sparse {
    #[serde(rename = "count")]
    pub(crate) elements: u64,
    pub(crate) indices: Place,
    pub(crate) values: Place,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Place {
    pub(crate) buffer_view: u32,
    #[serde(default)]
    pub(crate) byte_offset: u64,
    pub(crate) component_type: Option<u32>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BufferView {
    pub(crate) buffer: u32,
    #[serde(default)]
    pub(crate) byte_offset: u64,
    pub(crate) byte_length: u64,
    pub(crate) byte_stride: Option<u64>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Buffer {
    pub(crate) uri: Option<String>,
    pub(crate) byte_length: u64,
}
