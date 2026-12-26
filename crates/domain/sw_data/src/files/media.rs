//! What a file is, by its first bytes.

/// The first bytes of the kinds told apart, with where they begin.
const MARKS: [(usize, &[u8], &str); 16] = [
    (0, b"\x89PNG\r\n\x1a\n", "image/png"),
    (0, b"\xff\xd8\xff", "image/jpeg"),
    (0, b"GIF87a", "image/gif"),
    (0, b"GIF89a", "image/gif"),
    (8, b"WEBP", "image/webp"),
    (0, b"II*\0", "image/tiff"),
    (0, b"MM\0*", "image/tiff"),
    (0, b"%PDF-", "application/pdf"),
    (0, b"PK\x03\x04", "application/zip"),
    (0, b"\x1f\x8b", "application/gzip"),
    (0, b"\x28\xb5\x2f\xfd", "application/zstd"),
    (0, b"\x7fELF", "application/x-executable"),
    (0, b"MZ", "application/x-msdownload"),
    (0, b"#!/", "text/x-script"),
    (0, b"#! /", "text/x-script"),
    (0, b"SQLite format 3\0", "application/vnd.sqlite3"),
];

/// The endings that say which text a text is. Only a text is told by its name.
const TEXTS: [(&str, &str); 9] = [
    ("md", "text/markdown"),
    ("markdown", "text/markdown"),
    ("csv", "text/csv"),
    ("tsv", "text/tab-separated-values"),
    ("json", "application/json"),
    ("toml", "application/toml"),
    ("yaml", "application/yaml"),
    ("yml", "application/yaml"),
    ("svg", "image/svg+xml"),
];

/// Most of the first bytes that are looked at.
pub(super) const LOOKED_AT_MAX: usize = 4096;

/// What a file is whose bytes begin with `first`: a picture named `notes.txt` is a picture. For a text the ending of `name`
/// says which; `application/octet-stream` for bytes nothing here knows.
#[must_use]
pub fn media_type(name: &str, first: &[u8]) -> &'static str {
    let marked = MARKS.iter().find(|(from, mark, _)| first.get(*from..).is_some_and(|rest| rest.starts_with(mark)));
    if let Some((_, _, media_type)) = marked {
        return media_type;
    }
    let looked_at = first.get(..LOOKED_AT_MAX).unwrap_or(first);
    if !is_text(looked_at, looked_at.len() < first.len() || first.len() == LOOKED_AT_MAX) {
        return "application/octet-stream";
    }
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    let known = TEXTS.iter().find(|(text, _)| ending.eq_ignore_ascii_case(text));
    known.map_or("text/plain", |(_, media_type)| media_type)
}

/// Whether `bytes` are the start of a text in UTF-8; its last character may be `cut`.
fn is_text(bytes: &[u8], cut: bool) -> bool {
    let is_whole = match core::str::from_utf8(bytes) {
        Ok(_) => true,
        Err(error) => cut && error.error_len().is_none(),
    };
    is_whole && !bytes.iter().any(|byte| matches!(byte, 0..=8 | 14..=26 | 28..=31))
}
