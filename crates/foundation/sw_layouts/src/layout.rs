//! A layout and its file: the widgets with their sources by role, the roles with their pins, and the arrangement
//! the app shell keeps.

use core::fmt;
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};
use sw_api_types::{PRODUCT_MAX, role_is_valid};
use ww_si::Bytes;

/// Most widgets in one layout.
pub const WIDGETS_MAX: usize = 256;
/// Most roles in one layout, as many as a session has.
pub const ROLES_MAX: usize = 32;
/// Longest serial number a role is pinned to, in bytes, as long as the hub's.
pub const SERIAL_MAX: usize = 64;
/// Largest layout file read.
pub const FILE_MAX: Bytes<u32> = Bytes::new(1 << 20);
/// What a layout file says it is.
const FORMAT: &str = "scopewright-layout";
/// The version of the layout file written; a reader takes this one and older ones.
const VERSION: u32 = 1;

/// Where a widget takes its data from: a path in the API of the device or tape under a role, a track of the session's
/// store, two tracks of one run, or data without a place in time.
///
/// Written without a tag: a file of either kind reads by its fields, and one written before tracks reads as a device's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Source {
    /// A path in the API of the device or tape under a role.
    Device {
        /// The role: "pw0", "tape-2".
        role: String,
        /// The path in the device's API: "uart\[0\]", "plug.pd".
        path: String,
    },
    /// A track of the session's store (TL-20): the table or the histogram of its events.
    Track {
        /// The record hash of the track's run.
        record: [u8; 16],
        /// The nonce of the track's run.
        nonce: u64,
        /// The track's id in its run.
        track: u64,
    },
    /// Two series channels of the session's store (TL-262): the XY view's x and y.
    Pair {
        /// The channel drawn across.
        x: Channel,
        /// The channel drawn up.
        y: Channel,
    },
    /// An entry without a place in time (DATA-1): a table, a picture.
    Data {
        /// Where it is kept.
        kept: Kept,
        /// Its path there: "data/sweeps/efficiency".
        data: String,
    },
}

/// Where an entry is kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kept {
    /// In the project whose window shows the widget.
    Project,
    /// On this PC.
    Pc,
    /// In a place attached under this name.
    Attached(String),
}

/// One channel of a series track of the session's store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    /// The record hash of the track's run.
    pub record: [u8; 16],
    /// The nonce of the track's run.
    pub nonce: u64,
    /// The track's id in its run.
    pub track: u64,
    /// The channel, from 0.
    pub channel: u16,
}

/// A widget of a layout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Widget {
    /// The kind of widget: "timeline", "terminal", "inspector".
    pub kind: String,
    /// The source it is bound to; `None` too for one of a form this version does not read, so the rest of the layout
    /// opens and the widget says it has no source.
    #[serde(default, deserialize_with = "readable")]
    pub source: Option<Source>,
    /// Which of the widgets of this kind and source, from 0.
    #[serde(default)]
    pub instance: u16,
}

/// What a saved field holds, `None` where it is of a form this version does not read, such as one of an earlier
/// version: for `#[serde(default, deserialize_with = "readable")]`, so one such field does not lose the whole file.
///
/// # Errors
///
/// When the file itself does not read.
pub fn readable<'de, T: Deserialize<'de>, D: Deserializer<'de>>(from: D) -> Result<Option<T>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Saved<T> {
        Read(Option<T>),
        Unread(IgnoredAny),
    }
    Ok(match Saved::deserialize(from)? {
        Saved::Read(value) => value,
        Saved::Unread(_) => None,
    })
}

/// The app shell's arrangement of windows, pages, tiles and panels, in the shell's own form; only the shell reads it.
pub type Arrangement = serde_json::Value;

/// A role a person named or pinned: the layout takes it into the session when it is loaded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NamedRole {
    /// The role: "pw0", "bench-left".
    pub role: String,
    /// The product it takes: "portwright"; empty for a device that tells none.
    pub product: String,
    /// The serial number of the one device it takes; `None` takes any device of the product.
    #[serde(default)]
    pub pin: Option<String>,
}

impl NamedRole {
    /// Whether the role is one a session can take: a valid name, and a product and a serial that fit.
    fn is_valid(&self) -> bool {
        let product = self.product.len() <= PRODUCT_MAX;
        let pin = self.pin.as_ref().is_none_or(|serial| !serial.is_empty() && serial.len() <= SERIAL_MAX);
        role_is_valid(&self.role) && product && pin
    }
}

/// A layout: its widgets and the arrangement of windows, tiles and panels as the app shell writes it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// The widgets, at most [WIDGETS_MAX].
    #[serde(default)]
    pub widgets: Vec<Widget>,
    /// The roles a person named or pinned, at most [ROLES_MAX].
    #[serde(default)]
    pub roles: Vec<NamedRole>,
    /// The app shell's arrangement; only the shell reads it.
    #[serde(default)]
    pub shell: Arrangement,
}

/// A layout file: what it is, its version and the layout.
#[derive(Serialize, Deserialize)]
struct File<L> {
    format: String,
    version: u32,
    #[serde(flatten)]
    layout: L,
}

/// Why bytes are no layout.
#[derive(Debug)]
pub enum FormatError {
    /// The file is larger than [FILE_MAX].
    TooBig,
    /// The file is no JSON of a layout.
    Json(serde_json::Error),
    /// The file is no Scopewright layout.
    NotALayout,
    /// A newer Scopewright wrote the file.
    Newer {
        /// The file's version.
        version: u32,
    },
    /// The layout has more than [WIDGETS_MAX] widgets.
    TooManyWidgets,
    /// The layout has more than [ROLES_MAX] roles.
    TooManyRoles,
    /// A role's name, product or pin is not one a session takes.
    BadRole,
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooBig => write!(f, "a layout file has at most {} bytes", FILE_MAX.get()),
            Self::Json(e) => write!(f, "not a layout: {e}"),
            Self::NotALayout => f.write_str("not a Scopewright layout"),
            Self::Newer { version } => write!(f, "layout version {version} is newer than {VERSION}"),
            Self::TooManyWidgets => write!(f, "a layout has at most {WIDGETS_MAX} widgets"),
            Self::TooManyRoles => write!(f, "a layout has at most {ROLES_MAX} roles"),
            Self::BadRole => f.write_str("a role of the layout has a bad name, product or pin"),
        }
    }
}

impl core::error::Error for FormatError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Json(e) => Some(e),
            _ => None,
        }
    }
}

impl Layout {
    /// The layout in `file`, the bytes of a layout file.
    ///
    /// # Errors
    ///
    /// [FormatError] for bytes that are no layout file this version reads.
    pub fn parse(file: &[u8]) -> Result<Self, FormatError> {
        if u32::try_from(file.len()).map_or(true, |size| Bytes::new(size) > FILE_MAX) {
            return Err(FormatError::TooBig);
        }
        let file: File<Self> = serde_json::from_slice(file).map_err(FormatError::Json)?;
        if file.format != FORMAT {
            return Err(FormatError::NotALayout);
        }
        if file.version > VERSION {
            return Err(FormatError::Newer { version: file.version });
        }
        if file.layout.widgets.len() > WIDGETS_MAX {
            return Err(FormatError::TooManyWidgets);
        }
        if file.layout.roles.len() > ROLES_MAX {
            return Err(FormatError::TooManyRoles);
        }
        if !file.layout.roles.iter().all(NamedRole::is_valid) {
            return Err(FormatError::BadRole);
        }
        Ok(file.layout)
    }

    /// The layout as a file.
    ///
    /// # Errors
    ///
    /// [FormatError::Json] when the shell's arrangement does not serialize.
    pub fn to_bytes(&self) -> Result<Vec<u8>, FormatError> {
        let file = File { format: FORMAT.to_owned(), version: VERSION, layout: self };
        serde_json::to_vec_pretty(&file).map_err(FormatError::Json)
    }
}

#[cfg(test)]
mod tests {
    use super::{Channel, FormatError, Layout, NamedRole, Source, Widget};

    #[test]
    fn a_layout_reads_back_as_written() {
        let widget = Widget {
            kind: "terminal".to_owned(),
            source: Some(Source::Device { role: "pw0".to_owned(), path: "uart[0]".to_owned() }),
            instance: 0,
        };
        let table = Widget {
            kind: "event-table".to_owned(),
            source: Some(Source::Track { record: [7; 16], nonce: 3, track: 9 }),
            instance: 0,
        };
        let side = |nonce| Channel { record: [7; 16], nonce, track: 9, channel: 1 };
        let xy = Widget {
            kind: "xy-view".to_owned(),
            source: Some(Source::Pair { x: side(3), y: side(4) }),
            instance: 0,
        };
        let pinned = NamedRole {
            role: "bench-left".to_owned(),
            product: "portwright".to_owned(),
            pin: Some("B1".to_owned()),
        };
        let layout = Layout {
            widgets: vec![widget, table, xy],
            roles: vec![pinned],
            shell: serde_json::json!({"tiles": [1, 2]}),
        };
        let bytes = layout.to_bytes().expect("it serializes");
        assert_eq!(Layout::parse(&bytes).expect("it parses"), layout);
    }

    #[test]
    fn a_source_written_before_tracks_reads_as_a_device() {
        let text =
            r#"{"format":"scopewright-layout","version":1,"widgets":[{"kind":"terminal","source":{"role":"pw0","path":"uart[0]"}}]}"#;
        let layout = Layout::parse(text.as_bytes()).expect("it parses");
        let source = layout.widgets.first().and_then(|widget| widget.source.clone());
        assert_eq!(source, Some(Source::Device { role: "pw0".to_owned(), path: "uart[0]".to_owned() }));
    }

    #[test]
    fn a_source_of_a_form_no_longer_read_leaves_its_widget_unbound_and_the_rest_as_it_was() {
        // the pair of an XY view before TL-307: one run for both sides
        let record = [7; 16];
        let pair = serde_json::json!({"record": record, "nonce": 3, "x": [9, 0], "y": [9, 1]});
        let track = serde_json::json!({"record": record, "nonce": 3, "track": 9});
        let file = serde_json::json!({
            "format": "scopewright-layout",
            "version": 1,
            "widgets": [{"kind": "xy-view", "source": pair}, {"kind": "event-table", "source": track}],
        });
        let layout = Layout::parse(file.to_string().as_bytes()).expect("it parses");
        let sources: Vec<_> = layout.widgets.into_iter().map(|widget| (widget.kind, widget.source)).collect();
        let table = Source::Track { record, nonce: 3, track: 9 };
        assert_eq!(sources, [("xy-view".to_owned(), None), ("event-table".to_owned(), Some(table))]);
    }

    #[test]
    fn other_files_are_no_layout() {
        assert!(matches!(Layout::parse(b"{\"format\":\"x\",\"version\":1}"), Err(FormatError::NotALayout)));
        let newer = b"{\"format\":\"scopewright-layout\",\"version\":9}";
        assert!(matches!(Layout::parse(newer), Err(FormatError::Newer { version: 9 })));
        assert!(matches!(Layout::parse(b"not json"), Err(FormatError::Json(_))));
        let unknown = b"{\"format\":\"scopewright-layout\",\"version\":1,\"later\":true}";
        assert!(Layout::parse(unknown).is_ok(), "a reader takes fields it does not know");
    }

    #[test]
    fn a_role_a_session_cannot_take_is_refused() {
        let file = |role: &str| {
            let text = format!("{{\"format\":\"scopewright-layout\",\"version\":1,\"roles\":[{role}]}}");
            Layout::parse(text.as_bytes())
        };
        assert!(file(r#"{"role":"pw0","product":"portwright"}"#).is_ok(), "a role without a pin");
        assert!(file(r#"{"role":"pw0","product":""}"#).is_ok(), "the device of a role may tell no product");
        for bad in [
            r#"{"role":"../pw0","product":"portwright"}"#,
            r#"{"role":"","product":""}"#,
            r#"{"role":"pw0","product":"portwright","pin":""}"#,
        ] {
            assert!(matches!(file(bad), Err(FormatError::BadRole)), "{bad}");
        }
        let many = vec![r#"{"role":"pw0","product":"portwright"}"#; 33].join(",");
        assert!(matches!(file(&many), Err(FormatError::TooManyRoles)));
    }
}
