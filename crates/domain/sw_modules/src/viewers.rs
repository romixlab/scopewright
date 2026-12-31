//! What shows a file that a project keeps, and which files it takes (DATA-3).
//!
//! A reader declares the extensions of its files in its shape; a viewer declares its own here. Both are in the one list of
//! importers (FILE-26), so the menu, the dialogs and a drop know them without the UI. What a file really is its first bytes
//! say: [kept_as] tells by its media type which viewer shows it.

/// How a kept file is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShownAs {
    /// As a picture.
    Picture,
    /// As a note in Markdown.
    Note,
    /// As lines of text.
    Text,
}

/// A viewer of kept files.
#[derive(Debug, PartialEq, Eq)]
pub struct Viewer {
    /// Its id, which is that of the importer that keeps such files. It never changes.
    pub id: &'static str,
    /// The name of that importer for a person.
    pub name: &'static str,
    /// Which files it takes, in one line.
    pub about: &'static str,
    /// What such a file is, in a word: `picture`.
    pub holds: &'static str,
    /// How it shows them.
    pub shows: ShownAs,
    /// The extensions of such files, in lower case.
    pub extensions: &'static [&'static str],
}

/// The viewers there are.
pub const VIEWERS: &[Viewer] = &[
    Viewer {
        id: "picture",
        name: "Picture",
        about: "A picture (PNG, JPEG), kept in the project's data and shown there",
        holds: "picture",
        shows: ShownAs::Picture,
        extensions: &["png", "jpg", "jpeg"],
    },
    Viewer {
        id: "note",
        name: "Note",
        about: "A note in Markdown, kept in the project's data and shown there",
        holds: "note",
        shows: ShownAs::Note,
        extensions: &["md", "markdown"],
    },
    Viewer {
        id: "text",
        name: "Text",
        about: "A text of any kind (plain, JSON, TOML, YAML, XML, SVG), kept in the project's data and shown there",
        holds: "text",
        shows: ShownAs::Text,
        extensions: &["txt", "json", "toml", "yaml", "yml", "xml", "svg"],
    },
];

/// What a file is to the project that keeps it as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kept {
    /// This viewer shows it.
    Shown(&'static Viewer),
    /// It is a picture of this format, which no viewer draws.
    NotDrawn(&'static str),
    /// Nothing knows it: its bytes can be looked at.
    #[default]
    Unknown,
}

/// The formats of pictures that are known and not drawn.
const NOT_DRAWN: [(&str, &str); 3] = [("image/gif", "GIF"), ("image/webp", "WebP"), ("image/tiff", "TIFF")];

/// What a file of `media_type`, such as `text/plain; charset=utf-8`, is to the project. The name of a file says nothing here.
#[must_use]
pub fn kept_as(media_type: &str) -> Kept {
    let essence = media_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let shows = match essence.as_str() {
        "image/png" | "image/jpeg" => ShownAs::Picture,
        "text/markdown" => ShownAs::Note,
        "application/json" | "application/xml" | "application/toml" | "application/yaml" | "application/javascript" => ShownAs::Text,
        other if other.starts_with("text/") || other.ends_with("+xml") || other.ends_with("+json") => ShownAs::Text,
        other => {
            let format = NOT_DRAWN.iter().find(|(media, _)| *media == other);
            return format.map_or(Kept::Unknown, |(_, format)| Kept::NotDrawn(format));
        }
    };
    let viewer = VIEWERS.iter().find(|viewer| viewer.shows == shows);
    viewer.map_or(Kept::Unknown, Kept::Shown)
}

#[cfg(test)]
mod tests {
    use super::{Kept, ShownAs, VIEWERS, kept_as};

    #[test]
    fn the_media_type_alone_says_what_shows_a_file() {
        let shows = |media_type: &str| match kept_as(media_type) {
            Kept::Shown(viewer) => Some(viewer.shows),
            Kept::NotDrawn(_) | Kept::Unknown => None,
        };
        assert_eq!(shows("image/PNG"), Some(ShownAs::Picture));
        assert_eq!(shows("text/markdown; charset=utf-8"), Some(ShownAs::Note));
        assert_eq!(shows("image/svg+xml"), Some(ShownAs::Text));
        assert_eq!(kept_as("image/webp"), Kept::NotDrawn("WebP"));
        assert_eq!(kept_as("application/pdf"), Kept::Unknown);
    }

    #[test]
    fn each_way_to_show_a_file_has_one_viewer() {
        for shows in [ShownAs::Picture, ShownAs::Note, ShownAs::Text] {
            assert_eq!(VIEWERS.iter().filter(|viewer| viewer.shows == shows).count(), 1, "{shows:?}");
        }
    }
}
