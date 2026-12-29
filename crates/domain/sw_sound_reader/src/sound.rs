//! The reader of sound files of every format, and what it shares with that of raw samples.

use core::ops::Range;

use eventfull_reader_module::api::{FileHeadOwned, ReaderInfoOwned, RequestOwned, RestOwned, SignatureOwned, Sure};
use eventfull_reader_module::tables::{JobErrorOwned, Place, sentence};
use eventfull_reader_module::{Desk, Reader, Result as ReadResult, Work, failed, unfit};
use sw_sound_files::{EXTENSIONS, Encoding, Opening, SoundFile, SoundFileError};
use ww_si::Bytes;

use crate::FILES;
use crate::blocks::Blocks;
use crate::found::found;
use crate::pour::{Limit, pour};
use crate::recognise::{extension, sound};
use crate::rest::rest;

/// What the files of a format have at a place near their start. MP3 without tags and formats behind something else have no
/// such bytes: they are told by [recognise](Reader::recognise) alone.
const SIGNATURES: [(u32, &[u8]); 10] = [
    (8, b"WAVE"),
    (0, b"RF64"),
    (0, b"BW64"),
    (0, b"riff\x2e\x91\xcf\x11"),
    (0, b"fLaC"),
    (0, b"OggS"),
    (0, b"ID3"),
    (4, b"ftyp"),
    (0, b"caff"),
    (8, b"AIF"),
];

/// Why a work ends that would go on without end.
const NO_WAY_ON: &str = "The reader of sound files is faulty: it asks for bytes it has.";

/// Reads sound files.
pub(crate) struct Sound;

impl Reader for Sound {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: FILES.to_owned(),
            label: "Sound file".to_owned(),
            about: "Reads the sound of WAV, FLAC, MP3, M4A, MP4, Ogg, AIFF, CAF, RF64 and Wave64 files, all channels on one track. \
                    Of several sounds it reads the first, and of a film no picture."
                .to_owned(),
            extensions: EXTENSIONS.map(str::to_owned).to_vec(),
            signatures: SIGNATURES.map(|(at, bytes)| SignatureOwned { at, bytes: bytes.to_vec() }).to_vec(),
            settings: vec![],
        }
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        sound(file)
    }

    fn read(&self, request: RequestOwned, mut desk: Desk) -> Work<ReadResult<RestOwned>> {
        Box::pin(async move {
            let name = &request.file.name;
            let opened = opened(&mut desk, name).await?;
            give(desk, opened, name).await
        })
    }
}

/// Opens the file of `desk`, called `name`, and gives the bytes of it that are at hand with it.
async fn opened(desk: &mut Desk, name: &str) -> ReadResult<(SoundFile, Blocks)> {
    let blocks = Blocks::new(Bytes::new(desk.size()));
    let mut opening = Opening::new(blocks.source(), extension(name)).map_err(|error| refused(&error))?;
    loop {
        let lacking = match opening.step() {
            Ok(file) => return Ok((file, blocks)),
            Err(error) => lacking(&blocks, &error)?,
        };
        for block in lacking {
            let bytes = desk.bytes(block.start, block.end - block.start).await?;
            blocks.put(block.start, bytes);
        }
    }
}

/// Says what `file`, called `name`, holds, and gives its sound where that is wanted.
pub(crate) async fn give(mut desk: Desk, (mut file, blocks): (SoundFile, Blocks), name: &str) -> ReadResult<RestOwned> {
    let (first, encoding) = (file.damage(), file.head().encoding);
    let limit = Limit::of(&file)?;
    let found = found(&file, name)?;
    let wanted = desk.choose(found).await;
    let Some(recording) = wanted.recordings.first() else {
        return Ok(RestOwned::default());
    };
    let mut out = desk.open(recording).await?;
    let source = (&mut file, &blocks);
    let poured = match encoding {
        Encoding::Int8 | Encoding::Int16 => pour::<i16>(&mut out, source, limit).await?,
        Encoding::Int24 | Encoding::Int32 => pour::<i32>(&mut out, source, limit).await?,
        Encoding::Float32 | Encoding::Float64 => pour::<f32>(&mut out, source, limit).await?,
    };
    out.finish().await?;
    Ok(rest(file.head(), (first, file.damage()), &poured))
}

/// The stretches of the file to get before the step that failed with `error` is asked again.
///
/// # Errors
///
/// `error` is not about bytes that are missing.
pub(crate) fn lacking(blocks: &Blocks, error: &SoundFileError) -> ReadResult<Vec<Range<u64>>> {
    let SoundFileError::Wanted { at, len } = error else {
        return Err(refused(error));
    };
    let lacking = blocks.lacking(*at, *len);
    if lacking.is_empty() { Err(failed(NO_WAY_ON)) } else { Ok(lacking) }
}

/// `error` for the person, as a sentence.
pub(crate) fn refused(error: &SoundFileError) -> JobErrorOwned {
    let text = error.to_string();
    let mut letters = text.chars();
    let first: String = letters.next().map(|first| first.to_uppercase().collect()).unwrap_or_default();
    unfit(Place::All, sentence(&format!("{first}{}.", letters.as_str())))
}
