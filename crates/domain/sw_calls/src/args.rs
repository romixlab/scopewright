//! A call's arguments, as the gate and what it asks read them.

use core::cell::OnceCell;
use std::borrow::Cow;
use sw_actors::{ArgsShown, clipped};
use sw_api_types::{APPROVAL_ARGS_MAX, ARGS_TEXT_MAX};
use wire_weaver::authorize::Resource;
use ww_si::Bytes;

/// A call's arguments as JSON text, for an approval, an act and the rules that look at them. They are read at the first
/// look alone: a call that appends a thousand items runs without them ever being written out.
pub struct Args<'r> {
    resource: &'r Resource<'r>,
    read: OnceCell<ArgsText>,
}

/// What [Args] read.
struct ArgsText {
    /// The text, or why there is none.
    text: String,
    /// How much of them `text` does not show; not 0 for arguments that cannot be read.
    hidden: Bytes<u32>,
}

impl<'r> Args<'r> {
    /// The arguments of the call of `resource`, not read yet.
    pub fn of(resource: &'r Resource<'r>) -> Self {
        Self { resource, read: OnceCell::new() }
    }

    fn read(&self) -> &ArgsText {
        self.read.get_or_init(|| ArgsText::of(self.resource))
    }

    /// The start of their text for the act of a call that is `bound`; another leaves none, so it stays empty.
    pub fn kept(&self, bound: bool) -> String {
        if bound {
            clipped(self.text(), ARGS_TEXT_MAX)
        } else {
            String::new()
        }
    }

    /// Whether anybody looked at them yet.
    #[cfg(any(test, feature = "test-support"))]
    pub fn is_read(&self) -> bool {
        self.read.get().is_some()
    }

    /// Their text; `None` where it does not show them whole.
    pub fn whole(&self) -> Option<&str> {
        let read = self.read();
        (read.hidden == Bytes::new(0)).then_some(read.text.as_str())
    }

    /// Their text, however long; `None` where they cannot be read.
    pub fn full(&self) -> Option<Cow<'_, str>> {
        let long = || self.resource.payload_text(usize::MAX).ok().flatten().map(|shown| Cow::Owned(shown.text));
        self.whole().map(Cow::Borrowed).or_else(long)
    }
}

impl ArgsShown for Args<'_> {
    fn text(&self) -> &str {
        &self.read().text
    }

    fn hidden(&self) -> Bytes<u32> {
        self.read().hidden
    }
}

impl core::fmt::Debug for Args<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Args").field("read", &self.read.get().is_some()).finish_non_exhaustive()
    }
}

impl ArgsText {
    fn of(resource: &Resource<'_>) -> Self {
        match resource.payload_text(APPROVAL_ARGS_MAX) {
            Ok(Some(shown)) if shown.cut => {
                // Only the whole text tells its length.
                let whole = resource.payload_text(usize::MAX).ok().flatten();
                let hidden = whole.as_ref().and_then(|whole| whole.text.as_bytes().get(shown.text.len()..));
                Self {
                    hidden: hidden.map_or(Bytes::new(u32::MAX), size),
                    text: shown.text,
                }
            }
            Ok(Some(shown)) => Self { text: shown.text, hidden: Bytes::new(0) },
            Ok(None) => Self { text: String::new(), hidden: Bytes::new(0) },
            Err(e) => {
                let carried = resource.payload.as_ref().and_then(|payload| payload.bytes().ok());
                Self {
                    text: format!("(arguments not readable: {e})"),
                    hidden: carried.map_or(Bytes::new(1), |bytes| size(&bytes).max(Bytes::new(1))),
                }
            }
        }
    }
}

/// How long `bytes` are, or the most that fits.
fn size(bytes: &[u8]) -> Bytes<u32> {
    Bytes::new(u32::try_from(bytes.len()).unwrap_or(u32::MAX))
}
