//! The dotted path of a command as an agent writes it: `actors.list`, `devices.PW-1.plug.vbus_cycle`,
//! `devices.PW-1.uart[0].send`.

use sw_api_types::PATH_MAX;

/// Most segments in a path: deeper than any level of the API or of a device's.
pub(crate) const SEGMENTS_MAX: usize = 16;

/// Most bytes in a segment's name: a role's, as wire_weaver bounds a mount name.
pub(crate) const SEGMENT_NAME_MAX: usize = 64;

/// One segment of a path: an item's name, with an element's index for a resource array.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Segment<'a> {
    /// The item's name, or the role after `devices`.
    pub(crate) name: &'a str,
    /// The element of a resource array: `uart[0]`.
    // spirit-level: allow(exact-units-plain-number) the index of a wire_weaver resource array, a plain u32 on the wire
    pub(crate) index: Option<u32>,
}

/// Why a path text is not one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum PathError {
    /// Empty, or longer than [PATH_MAX] bytes.
    Length,
    /// More than [SEGMENTS_MAX] segments.
    TooDeep,
    /// A segment is empty or not a name with an optional `[index]`.
    BadSegment(String),
}

impl core::fmt::Display for PathError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Length => write!(f, "a path is 1 to {PATH_MAX} bytes"),
            Self::TooDeep => write!(f, "a path has at most {SEGMENTS_MAX} segments"),
            Self::BadSegment(segment) => {
                write!(
                    f,
                    "`{segment}` is not a segment: a name of at most {SEGMENT_NAME_MAX} letters, digits, `_` and `-`, then an optional `[index]`"
                )
            }
        }
    }
}

impl core::error::Error for PathError {}

/// The segments of `text`.
pub(crate) fn parse(text: &str) -> Result<Vec<Segment<'_>>, PathError> {
    if text.is_empty() || text.len() > PATH_MAX {
        return Err(PathError::Length);
    }
    let segments: Vec<&str> = text.split('.').collect();
    if segments.len() > SEGMENTS_MAX {
        return Err(PathError::TooDeep);
    }
    segments.into_iter().map(segment).collect()
}

fn segment(text: &str) -> Result<Segment<'_>, PathError> {
    let bad = || PathError::BadSegment(text.to_owned());
    let (name, index) = match text.split_once('[') {
        Some((name, rest)) => {
            let digits = rest.strip_suffix(']').ok_or_else(bad)?;
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                return Err(bad());
            }
            (name, Some(digits.parse().map_err(|_ignored: core::num::ParseIntError| bad())?))
        }
        None => (text, None),
    };
    if is_name(name) { Ok(Segment { name, index }) } else { Err(bad()) }
}

/// Whether `text` is 1 to [SEGMENT_NAME_MAX] letters, digits, `_` and `-`.
fn is_name(text: &str) -> bool {
    (1..=SEGMENT_NAME_MAX).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn segments_with_roles_and_indices() {
        let segments = parse("devices.PW-1.uart[12].send").expect("a path");
        assert_eq!(
            segments,
            [
                Segment { name: "devices", index: None },
                Segment { name: "PW-1", index: None },
                Segment { name: "uart", index: Some(12) },
                Segment { name: "send", index: None },
            ]
        );
    }

    #[test]
    fn refuses_what_is_not_a_path() {
        for text in ["", "a..b", "a.", "uart[]", "uart[x]", "uart[1", "a b", "uart[99999999999]"] {
            assert!(parse(text).is_err(), "{text:?} is refused");
        }
        assert_eq!(parse(&format!("{}a", "a.".repeat(SEGMENTS_MAX))), Err(PathError::TooDeep));
        assert_eq!(parse(&"a".repeat(PATH_MAX + 1)), Err(PathError::Length));
        let long = "r".repeat(SEGMENT_NAME_MAX + 1);
        assert_eq!(parse(&long), Err(PathError::BadSegment(long.clone())));
    }
}
