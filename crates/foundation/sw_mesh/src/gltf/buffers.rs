//! The numbers of a glTF file: buffers, the views into them, and the elements in those.

use super::json::{Accessor, Buffer, Root};
use crate::error::shown;
use crate::folder::{Budget, InnerPath};
use crate::raw::{f32_at, u16_at, u32_at};
use crate::{Folder, Limits, MeshError};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use exact_units::Bytes;
use std::borrow::Cow;
use std::collections::HashMap;

/// The kinds of a number, by the numbers glTF gives them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    I8,
    U8,
    I16,
    U16,
    U32,
    F32,
}

impl Kind {
    fn of(number: u32) -> Result<Self, MeshError> {
        Ok(match number {
            5120 => Self::I8,
            5121 => Self::U8,
            5122 => Self::I16,
            5123 => Self::U16,
            5125 => Self::U32,
            5126 => Self::F32,
            _ => return Err(MeshError::expected("a component type of glTF")),
        })
    }

    const fn len(self) -> usize {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::U32 | Self::F32 => 4,
        }
    }

    /// The number at `at`; a normalized one stands for -1 to 1 or 0 to 1.
    fn read(self, bytes: &[u8], at: usize, normalized: bool) -> Option<f64> {
        let number = match self {
            Self::I8 => bytes.get(at).map(|byte| f64::from(byte.cast_signed())),
            Self::U8 => bytes.get(at).map(|byte| f64::from(*byte)),
            Self::I16 => u16_at(bytes, at).map(|number| f64::from(number.cast_signed())),
            Self::U16 => u16_at(bytes, at).map(f64::from),
            Self::U32 => u32_at(bytes, at).map(f64::from),
            Self::F32 => f32_at(bytes, at).map(f64::from),
        }?;
        Some(if normalized { (number / self.most()).max(-1.0) } else { number })
    }

    /// The number that stands for 1 where numbers are normalized.
    const fn most(self) -> f64 {
        match self {
            Self::I8 => 127.0,
            Self::U8 => 255.0,
            Self::I16 => 32767.0,
            Self::U16 => 65535.0,
            Self::U32 | Self::F32 => 1.0,
        }
    }
}

/// Elements in a row: their bytes from the first on, and how far apart they begin.
struct Elements<'b> {
    bytes: &'b [u8],
    stride: usize,
    kind: Kind,
    normalized: bool,
}

impl Elements<'_> {
    fn read<const WIDTH: usize>(&self, element: usize) -> Option<[f64; WIDTH]> {
        let from = element.checked_mul(self.stride)?;
        let mut numbers = [0.0; WIDTH];
        for (k, number) in numbers.iter_mut().enumerate() {
            *number = self.kind.read(self.bytes, from.checked_add(k * self.kind.len())?, self.normalized)?;
        }
        Some(numbers)
    }
}

/// The buffers of a file.
pub(super) struct Buffers<'b> {
    root: &'b Root,
    buffers: Vec<Cow<'b, [u8]>>,
    /// How many more sparse elements are read, over all accessors and every use of them.
    sparse_left: u64,
}

const PAST_BUFFER: MeshError = MeshError::Cut("a buffer");

impl<'b> Buffers<'b> {
    /// Gets every buffer: `packed` is the one inside of a GLB file, which has `taken` bytes.
    pub(super) fn new(
        root: &'b Root,
        packed: Option<&'b [u8]>,
        taken: usize,
        (folder, limits): (&dyn Folder, &Limits),
    ) -> Result<Self, MeshError> {
        let mut budget = Budget::new(folder, taken, limits.file_max);
        let mut buffers = Vec::new();
        for (k, buffer) in root.buffers.0.iter().enumerate() {
            let bytes = match &buffer.uri {
                None => Cow::Borrowed(packed.filter(|_| k == 0).ok_or(MeshError::missing("the bytes of a buffer"))?),
                Some(uri) => Cow::Owned(named(buffer, uri, &mut budget)?),
            };
            if (bytes.len() as u64) < buffer.byte_length {
                return Err(PAST_BUFFER);
            }
            buffers.push(bytes);
        }
        Ok(Self { root, buffers, sparse_left: limits.vertices_max.get().into() })
    }

    /// The bytes of a view from `offset` on, and its stride.
    fn view(&self, view: u32, offset: u64) -> Result<(&[u8], Option<usize>), MeshError> {
        let view = self.root.buffer_views.0.get(view as usize).ok_or(MeshError::missing("a buffer view"))?;
        let buffer = self.buffers.get(view.buffer as usize).ok_or(MeshError::missing("a buffer"))?;
        let end = view.byte_offset.checked_add(view.byte_length).ok_or(PAST_BUFFER)?;
        let from = view.byte_offset.checked_add(offset).filter(|from| *from <= end).ok_or(PAST_BUFFER)?;
        let range = usize::try_from(from).ok().zip(usize::try_from(end).ok());
        let bytes = range.and_then(|(from, end)| buffer.get(from..end)).ok_or(PAST_BUFFER)?;
        Ok((bytes, view.byte_stride.map(|stride| usize::try_from(stride).unwrap_or(usize::MAX))))
    }

    /// The elements of an accessor, `WIDTH` numbers each. Only the sparse ones take memory.
    pub(super) fn numbers<const WIDTH: usize>(&mut self, accessor: u32, shape: &'static str) -> Result<Numbers<'_, WIDTH>, MeshError> {
        let accessor = self.root.accessors.0.get(accessor as usize).ok_or(MeshError::missing("an accessor"))?;
        if accessor.shape != shape {
            return Err(MeshError::expected("an accessor of the right type"));
        }
        let len = u32::try_from(accessor.elements).ok().ok_or(MeshError::expected("fewer elements in an accessor"))?;
        let kind = Kind::of(accessor.component_type)?;
        let sparse = accessor.sparse.as_ref().map_or(0, |sparse| sparse.elements);
        self.sparse_left = self.sparse_left.checked_sub(sparse).ok_or(MeshError::expected("fewer sparse elements"))?;
        let base = accessor.buffer_view.map(|view| self.view(view, accessor.byte_offset)).transpose()?;
        let base = base.map(|(bytes, stride)| Elements {
            bytes,
            stride: stride.unwrap_or(WIDTH * kind.len()),
            kind,
            normalized: accessor.normalized,
        });
        Ok(Numbers { base, sparse: self.sparse(accessor, kind)?, len })
    }

    /// The sparse elements of `accessor` by their places.
    fn sparse<const WIDTH: usize>(&self, accessor: &Accessor, kind: Kind) -> Result<HashMap<u32, [f64; WIDTH]>, MeshError> {
        let mut elements = HashMap::new();
        let Some(sparse) = &accessor.sparse else { return Ok(elements) };
        let places = Kind::of(sparse.indices.component_type.unwrap_or_default())?;
        let list = |bytes, stride, kind, normalized| Elements { bytes, stride, kind, normalized };
        let (bytes, _) = self.view(sparse.indices.buffer_view, sparse.indices.byte_offset)?;
        let places = list(bytes, places.len(), places, false);
        let (bytes, _) = self.view(sparse.values.buffer_view, sparse.values.byte_offset)?;
        let values = list(bytes, WIDTH * kind.len(), kind, accessor.normalized);
        for k in 0..sparse.elements as usize {
            let [place] = places.read(k).ok_or(PAST_BUFFER)?;
            elements.insert(place as u32, values.read(k).ok_or(PAST_BUFFER)?);
        }
        Ok(elements)
    }
}

/// The elements of an accessor, read one at a time: many parts may share one long accessor and use little of it each.
pub(super) struct Numbers<'b, const WIDTH: usize> {
    /// The elements in a buffer; all are zero without.
    base: Option<Elements<'b>>,
    /// Those that differ.
    sparse: HashMap<u32, [f64; WIDTH]>,
    len: u32,
}

impl<const WIDTH: usize> Numbers<'_, WIDTH> {
    /// How many there are, as the file says.
    pub(super) const fn len(&self) -> u32 {
        self.len
    }

    /// One of them.
    pub(super) fn get(&self, element: u32) -> Result<[f64; WIDTH], MeshError> {
        if element >= self.len {
            return Err(MeshError::missing("the corner of a triangle"));
        }
        if let Some(sparse) = self.sparse.get(&element) {
            return Ok(*sparse);
        }
        self.base.as_ref().map_or(Ok([0.0; WIDTH]), |base| base.read(element as usize).ok_or(PAST_BUFFER))
    }
}

/// The bytes of a buffer that has an address: in the address itself, or in a file of the folder.
fn named(buffer: &Buffer, uri: &str, budget: &mut Budget<'_>) -> Result<Vec<u8>, MeshError> {
    if let Some(data) = uri.strip_prefix("data:") {
        let (_, text) = data.split_once(";base64,").ok_or(MeshError::expected("a buffer in base64"))?;
        budget.take(Bytes::new(text.len() as u64))?;
        return STANDARD.decode(text).ok().ok_or(MeshError::expected("a buffer in base64"));
    }
    let path = InnerPath::of_uri(uri)?;
    if buffer.byte_length > budget.left().get() {
        // says it is too long before it is opened
        budget.take(Bytes::new(buffer.byte_length))?;
    }
    budget.read(&path, budget.left()).map_err(|source| MeshError::File { name: shown(uri), source })
}
