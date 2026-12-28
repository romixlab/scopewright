//! MP4 and M4A files: a tree of boxes. The first track of sound is read; a film's picture and other sounds are left out.

mod boxes;
mod entry;
mod packets;
mod times;

use crate::coded::{Coded, Kept, Packets, decoder};
use crate::error::SoundFileError;
use crate::file::Opened;
use crate::head::{Damage, Ends, Head};
use crate::input::{Input, be32, field, known};
use crate::table::Table;
use crate::tags::{Tags, text};
use boxes::{Found, boxes, child, read, read_child};
use entry::Entry;
use exact_units::units::Sample;
use exact_units::{Bytes, Count};
use times::{Times, of_itunes};

const CONTAINER: &str = "MP4";
/// Most tracks of a file looked at.
const TRACKS_MAX: usize = 64;
/// Most bytes read of a box that is no table.
const BOX_MAX: Bytes<u32> = Bytes::new(64 << 10);
/// Most bytes read of a tag.
const TAG_MAX: Bytes<u32> = Bytes::new(4 << 10);
/// The tags that are kept, by the plain name of what they say.
const NAMES: [([u8; 4], &str); 10] = [
    (*b"\xa9nam", "title"),
    (*b"\xa9ART", "artist"),
    (*b"aART", "album artist"),
    (*b"\xa9alb", "album"),
    (*b"\xa9day", "date"),
    (*b"\xa9gen", "genre"),
    (*b"\xa9wrt", "composer"),
    (*b"\xa9cmt", "comment"),
    (*b"\xa9too", "encoder"),
    (*b"cprt", "copyright"),
];

/// The tracks of a file.
#[derive(Default)]
struct Tracks {
    /// The inside of the first one of sound.
    sound: Option<(Found, Found)>,
    has_more: bool,
    has_picture: bool,
}

/// Opens the sound in `input`, an MP4 file.
pub(crate) fn open(input: &mut Input) -> Result<Opened, SoundFileError> {
    let whole = Found::whole(input.len());
    let Some(movie) = child(input, whole, *b"moov")? else {
        return Err(SoundFileError::header(CONTAINER, "it has no list of its tracks, which may be past a cut end"));
    };
    let tracks = tracks(input, movie)?;
    let (track, media) = tracks.sound.ok_or(SoundFileError::header(CONTAINER, "it has no track of sound"))?;
    let (table, entry) = stored(input, media)?;
    let times = Times::read(input, (movie, track, media), &entry)?;
    let packets = listed(input, (movie, table), &times)?;
    let total = packets.samples();
    let mut tags = Tags::default();
    let list = tag_list(input, movie, track)?;
    let said = read_tags(input, list, &mut tags)?;
    let said = said.and_then(|text| of_itunes(&text, total)).or_else(|| times.kept(total));
    let (kept, ends) = ends(said, total, entry.is_exact());
    let damage = Damage {
        is_cut: packets.is_past(input.len()),
        has_more: tracks.has_more,
        has_picture: tracks.has_picture,
        ..Damage::default()
    };
    let head = Head {
        container: "mp4",
        codec: entry.name(),
        bits: entry.bits,
        encoding: entry.encoding(),
        shape: entry.shape,
        samples: kept.samples,
        ends,
        tags: tags.into_list(),
    };
    let coded = Coded::new(Packets::Listed(packets), decoder(entry.codec, &entry.config)?, entry.shape, kept);
    Ok(Opened { head, body: coded.into(), damage })
}

/// The tables of the sound of a track, whose inside is `media`, and how it is stored.
fn stored(input: &mut Input, media: Found) -> Result<(Found, Entry), SoundFileError> {
    let missing = || SoundFileError::header(CONTAINER, "it does not say how its sound is stored");
    let table = path(input, media, &[*b"minf", *b"stbl"])?.ok_or_else(missing)?;
    let description = read_child(input, table, *b"stsd", BOX_MAX)?.ok_or_else(missing)?;
    Ok((table, Entry::read(&description)?))
}

/// The packets `table` of `movie` lists. A file in fragments lists none there.
fn listed(input: &mut Input, (movie, table): (Found, Found), times: &Times) -> Result<Table, SoundFileError> {
    let packets = packets::read(input, table, times)?;
    if packets.samples().get() == 0 && child(input, movie, *b"mvex")?.is_some() {
        return Err(SoundFileError::codec(CONTAINER, "its sound in fragments"));
    }
    Ok(packets)
}

/// The part kept of a sound of `total` samples that says `said` of it, and what became of the rest. The encoder of an exact
/// one (`is_exact`) adds nothing.
const fn ends(said: Option<Kept>, total: Count<Sample, u64>, is_exact: bool) -> (Kept, Ends) {
    let whole = Kept { skipped: Count::new(0), samples: Some(total) };
    match (said, is_exact) {
        (Some(kept), true) if kept.skipped.get() == 0 => (kept, Ends::Whole),
        (Some(kept), _) => (kept, Ends::Cut),
        (None, true) => (whole, Ends::Whole),
        (None, false) => (whole, Ends::Unknown),
    }
}

/// The box at the end of `names`, each inside the one before, in `within`.
fn path(input: &mut Input, within: Found, names: &[[u8; 4]]) -> Result<Option<Found>, SoundFileError> {
    let mut at = within;
    for name in names {
        let Some(found) = child(input, at, *name)? else { return Ok(None) };
        at = found;
    }
    Ok(Some(at))
}

/// The tracks in `movie`.
fn tracks(input: &mut Input, movie: Found) -> Result<Tracks, SoundFileError> {
    let mut tracks = Tracks::default();
    let all = boxes(input, movie)?;
    for track in all.into_iter().filter(|found| found.name == *b"trak").take(TRACKS_MAX) {
        let Some(media) = child(input, track, *b"mdia")? else { continue };
        let handler = read_child(input, media, *b"hdlr", BOX_MAX)?;
        match handler.and_then(|handler| field(&handler, 8)) {
            Some(kind) if kind == *b"soun" && tracks.sound.is_none() => tracks.sound = Some((track, media)),
            Some(kind) if kind == *b"soun" => tracks.has_more = true,
            Some(kind) if kind == *b"vide" => tracks.has_picture = true,
            _ => {}
        }
    }
    Ok(tracks)
}

/// The list of tags of `movie`, or of `track` where that has none.
fn tag_list(input: &mut Input, movie: Found, track: Found) -> Result<Option<Found>, SoundFileError> {
    for within in [movie, track] {
        let Some(meta) = path(input, within, &[*b"udta", *b"meta"])? else {
            continue;
        };
        // a version and flags stand before the boxes of MP4, not before those of QuickTime
        let head = read(input, meta, Bytes::new(8))?;
        let meta = if field(&head, 4) == Some(*b"hdlr") { meta } else { meta.after(4) };
        if let Some(list) = child(input, meta, *b"ilst")? {
            return Ok(Some(list));
        }
    }
    Ok(None)
}

/// The text of `tag`; none for one that holds something else.
fn tag_text(input: &mut Input, tag: Found) -> Result<Option<String>, SoundFileError> {
    let data = read_child(input, tag, *b"data", TAG_MAX)?;
    // its kind, 1 for text, and its language come first
    let data = data.filter(|data| be32(data, 0) == Some(1));
    Ok(data.and_then(|data| data.get(8..).map(text)))
}

/// Keeps the text in `list` in `tags`; what iTunes says of the silence around the sound is given back.
fn read_tags(input: &mut Input, list: Option<Found>, tags: &mut Tags) -> Result<Option<String>, SoundFileError> {
    let Some(list) = list else { return Ok(None) };
    let mut silence = None;
    for tag in boxes(input, list)? {
        if let Some(name) = known(tag.name, &NAMES) {
            tags.put(name, &tag_text(input, tag)?.unwrap_or_default());
        } else if tag.name == *b"----" {
            silence = read_own_tag(input, tag, tags)?.or(silence);
        }
    }
    Ok(silence)
}

/// Keeps the text of `tag`, which has a name of its own, in `tags`; what iTunes says of the silence is given back.
fn read_own_tag(input: &mut Input, tag: Found, tags: &mut Tags) -> Result<Option<String>, SoundFileError> {
    let Some(value) = tag_text(input, tag)? else { return Ok(None) };
    let name = read_child(input, tag, *b"name", TAG_MAX)?.unwrap_or_default();
    let name = name.get(4..).map(text).unwrap_or_default();
    if name == "iTunSMPB" {
        return Ok(Some(value));
    }
    if !name.starts_with("iTun") {
        tags.put(&name, &value);
    }
    Ok(None)
}
