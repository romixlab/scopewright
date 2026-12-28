//! MP4 and M4A files: a tree of boxes. The first track of sound is read; a film's picture and other sounds are left out.

mod boxes;
mod entry;
mod packets;
mod times;

use crate::coded::{Coded, Kept, Packets, decoder};
use crate::error::SoundFileError;
use crate::file::Opened;
use crate::head::{Damage, Ends, Head};
use crate::input::{Input, be32, field};
use crate::tags::{Tags, text};
use boxes::{Found, boxes, child, read, read_child};
use entry::Entry;
use exact_units::{Bytes, Count};
use times::{Times, of_itunes};

const CONTAINER: &str = "MP4";
/// Most tracks of a file looked at.
const TRACKS_MAX: usize = 64;
/// Most bytes read of a box that is no table.
const BOX_MAX: Bytes<u32> = Bytes::new(64 << 10);
/// Most bytes read of a tag.
const TAG_MAX: Bytes<u32> = Bytes::new(4 << 10);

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
    let missing = SoundFileError::header(CONTAINER, "it does not say how its sound is stored");
    let Some(table) = path(input, media, &[*b"minf", *b"stbl"])? else {
        return Err(missing);
    };
    let Some(description) = read_child(input, table, *b"stsd", BOX_MAX)? else {
        return Err(missing);
    };
    let entry = Entry::read(&description)?;
    let times = Times::read(input, (movie, track, media), &entry)?;
    let packets = packets::read(input, table, &times)?;
    let total = packets.samples();
    if total.get() == 0 && child(input, movie, *b"mvex")?.is_some() {
        return Err(SoundFileError::codec(CONTAINER, "its sound in fragments"));
    }
    let mut tags = Tags::default();
    let mut said = None;
    if let Some(list) = tag_list(input, movie, track)? {
        said = read_tags(input, list, &mut tags)?.and_then(|text| of_itunes(&text, total));
    }
    let (kept, ends) = match said.or_else(|| times.kept(total)) {
        Some(kept) if entry.is_exact() && kept.skipped.get() == 0 => (kept, Ends::Whole),
        Some(kept) => (kept, Ends::Cut),
        None => {
            let ends = if entry.is_exact() { Ends::Whole } else { Ends::Unknown };
            (Kept { skipped: Count::new(0), samples: Some(total) }, ends)
        }
    };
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

/// Keeps the text in `list` in `tags`; what iTunes says of the silence around the sound is given back.
fn read_tags(input: &mut Input, list: Found, tags: &mut Tags) -> Result<Option<String>, SoundFileError> {
    let mut silence = None;
    for tag in boxes(input, list)? {
        let name = match &tag.name {
            b"\xa9nam" => "title",
            b"\xa9ART" => "artist",
            b"aART" => "album artist",
            b"\xa9alb" => "album",
            b"\xa9day" => "date",
            b"\xa9gen" => "genre",
            b"\xa9wrt" => "composer",
            b"\xa9cmt" => "comment",
            b"\xa9too" => "encoder",
            b"cprt" => "copyright",
            b"----" => "",
            _ => continue,
        };
        let Some(data) = read_child(input, tag, *b"data", TAG_MAX)? else {
            continue;
        };
        // its kind, 1 for text, and its language come first
        let is_text = be32(&data, 0) == Some(1);
        let Some(value) = data.get(8..).filter(|_| is_text).map(text) else {
            continue;
        };
        if !name.is_empty() {
            tags.put(name, &value);
            continue;
        }
        let own = read_child(input, tag, *b"name", TAG_MAX)?.unwrap_or_default();
        let own = own.get(4..).map(text).unwrap_or_default();
        if own == "iTunSMPB" {
            silence = Some(value);
        } else if !own.starts_with("iTun") {
            tags.put(&own, &value);
        }
    }
    Ok(silence)
}
