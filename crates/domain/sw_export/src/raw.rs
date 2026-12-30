//! Samples alone in a file, as a format of [eventfull_export_module] (FILE-25): what a radio tool calls raw IQ.
//!
//! The numbers stand one after the other, little endian, in the type they were recorded in. A complex sample is two of them,
//! I before Q, and several channels take turns, a whole sample each. Samples of 24 bits take four bytes. The file says
//! nothing of itself: what it leaves out is told before the export, gaps above all.

use eventfull_export_module::api::{
    ChannelOwned, FactOwned, FilePlanOwned, FormatInfoOwned, LossKind, LossOwned, Parts, Place, Preview, Ratio, RequestOwned, ScalarOwned,
    ShapeKind, ShapeOwned, Stored, Takes, VerdictOwned,
};
use eventfull_export_module::feed::SampleValues;
use eventfull_export_module::losses::not_held;
use eventfull_export_module::{BlockFormat, BlockJob, BlockWriting, Result, bad_block, failed, unfit};
use std::io::Write as _;

/// The extension of the file.
const EXTENSION: &str = "iq";
/// Why samples of a type this version does not know are refused.
const UNKNOWN: &str = "The samples are of a type this version does not know.";

/// The types of the numbers in words.
const TYPES: [(Stored, &str); 11] = [
    (Stored::I8, "8-bit signed"),
    (Stored::U8, "8-bit unsigned"),
    (Stored::I16, "16-bit signed"),
    (Stored::U16, "16-bit unsigned"),
    (Stored::I24, "24-bit signed in 32 bits"),
    (Stored::I32, "32-bit signed"),
    (Stored::U32, "32-bit unsigned"),
    (Stored::I64, "64-bit signed"),
    (Stored::U64, "64-bit unsigned"),
    (Stored::F32, "32-bit float"),
    (Stored::F64, "64-bit float"),
];

/// The samples alone.
pub(crate) struct Raw;

impl BlockFormat for Raw {
    fn info(&self) -> FormatInfoOwned {
        FormatInfoOwned {
            id: EXTENSION.to_owned(),
            label: "Raw IQ".to_owned(),
            about: "The samples alone as they were recorded, little endian, I before Q.".to_owned(),
            extensions: vec![EXTENSION.to_owned()],
            media_type: "application/octet-stream".to_owned(),
            takes: vec![Takes { shape: ShapeKind::SampleBlocks, tracks_max: 1 }],
            preview: Preview::None,
            settings: Vec::new(),
        }
    }

    fn check(&self, request: &RequestOwned) -> Result<VerdictOwned> {
        let samples = Samples::of(request)?;
        Ok(VerdictOwned {
            losses: samples.losses(),
            files: vec![FilePlanOwned { suffix: String::new(), extension: EXTENSION.to_owned() }],
            about: samples.about(),
        })
    }

    fn write(&self, job: BlockJob) -> BlockWriting {
        Box::pin(write(job))
    }
}

/// Writes the samples of `job`, those after a gap right behind those before it.
async fn write(mut job: BlockJob) -> Result<Vec<LossOwned>> {
    let mut file = job.file(0);
    let mut bytes = Vec::new();
    while let Some(stretch) = job.samples().await? {
        little_endian(&stretch.values, &mut bytes)?;
        if !bytes.is_empty() {
            file.write_all(&bytes).map_err(failed)?;
        }
    }
    Ok(Vec::new())
}

/// Puts `values` into `bytes` as the file holds them, in place of what was there.
// spirit-level: allow(function-complexity) one conversion per type of number, a split would scatter them
fn little_endian(values: &SampleValues, bytes: &mut Vec<u8>) -> Result<()> {
    match values {
        SampleValues::I8(v) => put(v, i8::to_le_bytes, bytes),
        SampleValues::U8(v) => put(v, u8::to_le_bytes, bytes),
        SampleValues::I16(v) => put(v, i16::to_le_bytes, bytes),
        SampleValues::U16(v) => put(v, u16::to_le_bytes, bytes),
        SampleValues::I32(v) => put(v, i32::to_le_bytes, bytes),
        SampleValues::U32(v) => put(v, u32::to_le_bytes, bytes),
        SampleValues::I64(v) => put(v, i64::to_le_bytes, bytes),
        SampleValues::U64(v) => put(v, u64::to_le_bytes, bytes),
        SampleValues::F32(v) => put(v, f32::to_le_bytes, bytes),
        SampleValues::F64(v) => put(v, f64::to_le_bytes, bytes),
        SampleValues::Bool(_) => return Err(bad_block("Samples of one bit, which the request did not say.")),
    }
    Ok(())
}

/// Puts `values` into `bytes`, `N` bytes each.
fn put<T: Copy, const N: usize>(values: &[T], to_bytes: impl Fn(T) -> [u8; N], bytes: &mut Vec<u8>) {
    bytes.clear();
    bytes.resize(size_of_val(values), 0);
    for (to, value) in bytes.as_chunks_mut::<N>().0.iter_mut().zip(values) {
        *to = to_bytes(*value);
    }
}

/// What the file holds.
struct Samples<'r> {
    channels: &'r [ChannelOwned],
    stored: Stored,
    parts: Parts,
    rate: Ratio,
    /// The samples written, where their number is known.
    held: Option<u64>,
    /// Those not recorded; none where their number is not known.
    missing: Option<u64>,
}

impl<'r> Samples<'r> {
    fn of(request: &'r RequestOwned) -> Result<Self> {
        let track = request.tracks.first().ok_or_else(|| unfit(Place::Export, "There is no recording to write."))?;
        let ShapeOwned::SampleBlocks { channels, stored, rate, frames, missing, recorded, .. } = &track.shape else {
            return Err(unfit(Place::Track(0), "The track holds no samples."));
        };
        if stored.size().is_none() || recorded.parts.count().is_none() {
            return Err(unfit(Place::Track(0), UNKNOWN));
        }
        Ok(Self {
            channels,
            stored: *stored,
            parts: recorded.parts,
            rate: *rate,
            held: frames.zip(*missing).map(|(frames, missing)| frames.saturating_sub(missing)),
            missing: *missing,
        })
    }

    fn losses(&self) -> Vec<LossOwned> {
        let track = Place::Track(0);
        let mut losses = Vec::new();
        if let Some(missing) = self.missing.filter(|missing| *missing > 0) {
            let left_out = match missing {
                1 => "1 sample was not recorded and is left out".to_owned(),
                missing => format!("{missing} samples were not recorded and are left out"),
            };
            let text = format!("{left_out}: what follows a gap moves up to it. Raw IQ with SigMF keeps the gaps.");
            losses.push(LossOwned { place: track, kind: LossKind::Cut, text });
        }
        losses.push(not_held(track, "the sample rate, the start and the type of the samples"));
        for (part, channel) in (0..).zip(self.channels) {
            let place = Place::Part { track: 0, part };
            if channel.scale.is_some() {
                losses.push(not_held(place, "the scale, and the samples are the stored numbers"));
            }
            if !channel.unit.is_empty() {
                losses.push(not_held(place, "the unit"));
            }
        }
        losses
    }

    fn about(&self) -> Vec<FactOwned> {
        let said = |name: &str, value, unit: &str| FactOwned { name: name.to_owned(), value, unit: unit.to_owned() };
        let mut about = vec![
            said("Type", ScalarOwned::Text(self.type_name()), ""),
            said("Sample rate", ScalarOwned::Ratio { num: self.rate.num.into(), den: self.rate.den }, "Hz"),
        ];
        let numbers = self.channels.len().checked_mul(self.parts.count().unwrap_or(1));
        let bytes = numbers
            .zip(self.stored.size())
            .and_then(|(numbers, size)| i128::try_from(numbers.checked_mul(size)?).ok());
        if let Some((held, bytes)) = self.held.zip(bytes) {
            about.push(said("Samples", ScalarOwned::Int(held.into()), ""));
            about.push(said("Size", ScalarOwned::Int(i128::from(held) * bytes), "B"));
        }
        about
    }

    /// The type of the numbers, in words a tool that opens the file asks for.
    fn type_name(&self) -> String {
        let named = TYPES.iter().find(|(stored, _)| *stored == self.stored);
        let number = named.map_or("unknown", |(_, name)| *name);
        let pairs = if self.parts == Parts::Iq { ", I/Q pairs" } else { "" };
        format!("{number}, little endian{pairs}")
    }
}
