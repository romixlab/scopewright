//! The parts of a record, read one after another; a read past its end gives nothing.

/// Most entries of a map of texts.
const TEXTS_MAX: usize = 4_096;

/// The content of a record that is not read yet.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Take<'b>(pub(crate) &'b [u8]);

impl<'b> Take<'b> {
    fn array<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (value, left) = self.0.split_first_chunk()?;
        self.0 = left;
        Some(*value)
    }

    fn head(&mut self) -> Option<(u8, u64)> {
        let [kind] = self.array()?;
        Some((kind, self.u64()?))
    }

    /// The next record: its kind and its content; none, and nothing is taken, where it is cut.
    pub(crate) fn record(&mut self) -> Option<(u8, &'b [u8])> {
        let mut after = *self;
        let (kind, length) = after.head()?;
        let content = after.bytes(length)?;
        *self = after;
        Some((kind, content))
    }

    pub(crate) fn u16(&mut self) -> Option<u16> {
        self.array().map(u16::from_le_bytes)
    }

    pub(crate) fn u32(&mut self) -> Option<u32> {
        self.array().map(u32::from_le_bytes)
    }

    pub(crate) fn u64(&mut self) -> Option<u64> {
        self.array().map(u64::from_le_bytes)
    }

    /// The next `length` bytes.
    fn bytes(&mut self, length: u64) -> Option<&'b [u8]> {
        let (value, left) = self.0.split_at_checked(usize::try_from(length).ok()?)?;
        self.0 = left;
        Some(value)
    }

    /// Bytes behind their length of 32 bits.
    pub(crate) fn short(&mut self) -> Option<&'b [u8]> {
        let length = self.u32()?;
        self.bytes(length.into())
    }

    pub(crate) fn text(&mut self) -> Option<&'b str> {
        str::from_utf8(self.short()?).ok()
    }

    /// A map of texts; none where it has more than [TEXTS_MAX].
    pub(crate) fn texts(&mut self) -> Option<Vec<(String, String)>> {
        let mut map = Take(self.short()?);
        let mut texts = Vec::new();
        while !map.0.is_empty() {
            if texts.len() >= TEXTS_MAX {
                return None;
            }
            texts.push((map.text()?.to_owned(), map.text()?.to_owned()));
        }
        Some(texts)
    }
}

/// The head of a record: its kind and the length of its content.
pub(crate) fn head(bytes: &[u8]) -> Option<(u8, u64)> {
    Take(bytes).head()
}
