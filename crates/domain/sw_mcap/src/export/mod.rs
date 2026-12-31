//! The export: a track as one or more channels of protobuf messages (FILE-27).
//!
//! | Data | Messages |
//! |---|---|
//! | rows with a time | one a row, a field for each column; `foxglove.Log` where the columns are those of a log line |
//! | samples | one a frame, a double for each channel |
//! | CAN frames | `scopewright.CanFrame`, a channel for each bus |
//! | levels | `scopewright.Level`, a channel for each signal |
//!
//! Every message has one time, that of the session's clock: nanoseconds since 1970 where it has a date, else since the start
//! of the export. A number that was not recorded is NaN, at which both viewers break the curve; any other value that was
//! not recorded is absent. The metadata record `scopewright.clock` tells the clock, `scopewright.facts` what is known of
//! the track with the stretches not recorded, and `scopewright.gaps` the frames missing among samples.

mod frames;
mod name;
mod notes;
mod rows;
mod samples;
mod schema;
mod time;

use crate::container::{ChannelText, SchemaText, Writer as Container};
use eventfull_export_module::api::{
    BlockOwned, DataOwned, FilePlanOwned, FormatInfoOwned, LossOwned, Place, Preview, RequestOwned, ShapeKind, ShapeOwned, Takes,
    TrackOwned, VerdictOwned,
};
use eventfull_export_module::settings::{Group as _, OriginSettings, read};
use eventfull_export_module::{End, Files, Format, OutFile, Result, Writer, bad_block, failed, unfit};
use schema::TypeDef;
use std::collections::BTreeMap;
use time::LogTimes;
use ww_si::Nanos;

/// What the names of the metadata records and message types of this export begin with.
pub(crate) const OWN: &str = "scopewright.";
/// How the messages are written.
const PROTOBUF: &str = "protobuf";

/// MCAP with protobuf messages, which Foxglove, Rerun and the tools of ROS 2 open.
#[derive(Debug, Clone, Copy, Default)]
pub struct McapFormat;

impl Format for McapFormat {
    fn info(&self) -> FormatInfoOwned {
        FormatInfoOwned {
            id: "mcap".to_owned(),
            label: "MCAP for Foxglove and Rerun".to_owned(),
            about: "Messages with a time and a schema in an open container, which Foxglove, Rerun and the tools of ROS 2 open.".to_owned(),
            extensions: vec!["mcap".to_owned()],
            media_type: "application/octet-stream".to_owned(),
            takes: [ShapeKind::Table, ShapeKind::Samples, ShapeKind::CanFrames, ShapeKind::Levels]
                .map(|shape| Takes { shape, tracks_max: 1 })
                .to_vec(),
            preview: Preview::Rows,
            settings: vec![OriginSettings::ID.to_owned()],
        }
    }

    fn check(&self, request: &RequestOwned) -> Result<VerdictOwned> {
        let track = only(request)?;
        let mut losses = LogTimes::of(&track.clock).losses();
        losses.extend(Body::of(track)?.losses());
        if !read::<OriginSettings>(request)?.facts {
            losses.extend(notes::left_out(request, track));
        }
        let file = FilePlanOwned { suffix: String::new(), extension: "mcap".to_owned() };
        Ok(VerdictOwned { losses, files: vec![file], about: Vec::new() })
    }

    fn begin(&self, request: RequestOwned, files: Files) -> Result<Box<dyn Writer>> {
        let track = only(&request)?;
        let topic = if track.name.trim().is_empty() {
            &request.title
        } else {
            &track.name
        };
        let mut file = File {
            out: Container::new(files.file(0), &request.program).map_err(failed)?,
            source: track.source.clone(),
            topic: if topic.trim().is_empty() {
                "data".to_owned()
            } else {
                topic.clone()
            },
        };
        let mut body = Body::of(track)?;
        body.begin(&mut file)?;
        let mut metadata = vec![notes::clock(&track.clock)];
        if read::<OriginSettings>(&request)?.facts {
            metadata.push(notes::facts(&request, track));
        }
        Ok(Box::new(Writing { file, body, metadata }))
    }
}

/// The track of `request`.
fn only(request: &RequestOwned) -> Result<&TrackOwned> {
    request.tracks.first().ok_or_else(|| unfit(Place::Export, "There is no track to write."))
}

/// The file while it is written.
struct File {
    out: Container<OutFile>,
    /// The device or file the track is from; empty where nobody knows.
    source: String,
    /// The name of its channel, or the first part of theirs.
    topic: String,
}

/// A channel to begin.
struct ChannelDef<'a> {
    topic: &'a str,
    schema: u16,
    /// What is known of it and its fields.
    metadata: BTreeMap<String, String>,
}

impl File {
    /// Adds the type `def` and gives its number.
    fn schema(&mut self, def: &TypeDef) -> Result<u16> {
        let schema = SchemaText { name: &def.name, encoding: PROTOBUF, data: &def.descriptor };
        self.out.schema(schema).map_err(failed)
    }

    /// Adds a channel and gives its number.
    fn channel(&mut self, def: ChannelDef<'_>) -> Result<u16> {
        let mut metadata = def.metadata;
        if !self.source.is_empty() {
            metadata.insert("source".to_owned(), self.source.clone());
        }
        let channel = ChannelText {
            schema: def.schema,
            topic: def.topic,
            encoding: PROTOBUF,
            metadata: &metadata,
        };
        self.out.channel(channel).map_err(failed)
    }

    fn message(&mut self, channel: u16, at: Nanos<u64>, data: &[u8]) -> Result<()> {
        self.out.message(channel, at, data).map_err(failed)
    }
}

/// How the blocks of the track are written.
enum Body {
    Rows(rows::Rows),
    Samples(samples::Samples),
    Frames(frames::Frames),
    Levels(frames::Levels),
}

impl Body {
    fn of(track: &TrackOwned) -> Result<Self> {
        let times = LogTimes::of(&track.clock);
        match &track.shape {
            ShapeOwned::Table { columns, .. } => rows::Rows::of(columns, times).map(Self::Rows),
            shape @ ShapeOwned::Samples { .. } => samples::Samples::of(shape, times).map(Self::Samples),
            ShapeOwned::CanFrames { buses, .. } => Ok(Self::Frames(frames::Frames::of(buses, times))),
            ShapeOwned::Levels { signals, .. } => Ok(Self::Levels(frames::Levels::of(signals, times))),
            _ => Err(unfit(
                Place::Track(0),
                "MCAP holds messages with a time, and this is none of the data it is written of.",
            )),
        }
    }

    /// What the head of the track already says is not kept.
    fn losses(&self) -> Vec<LossOwned> {
        match self {
            Self::Rows(rows) => rows.losses(),
            Self::Samples(samples) => samples.losses(),
            Self::Frames(_) | Self::Levels(_) => Vec::new(),
        }
    }

    /// Writes the types and the channels.
    fn begin(&mut self, file: &mut File) -> Result<()> {
        match self {
            Self::Rows(rows) => rows.begin(file),
            Self::Samples(samples) => samples.begin(file),
            Self::Frames(frames) => frames.begin(file),
            Self::Levels(levels) => levels.begin(file),
        }
    }

    fn block(&mut self, data: DataOwned, file: &mut File) -> Result<()> {
        match (self, data) {
            (Self::Rows(rows), DataOwned::Table(columns)) => rows.block(&columns, file),
            (Self::Samples(samples), DataOwned::Samples { missing, values }) => samples.block((missing, &values), file),
            (Self::Frames(frames), DataOwned::CanFrames(block)) => frames.block(&block, file),
            (Self::Levels(levels), DataOwned::Levels(block)) => levels.block(&block, file),
            _ => Err(bad_block("The block is not of the shape of its track.")),
        }
    }

    /// What only the data showed.
    fn end(&mut self) -> (Option<notes::Note>, Vec<LossOwned>) {
        match self {
            Self::Rows(rows) => (None, rows.end()),
            Self::Samples(samples) => samples.end(),
            Self::Frames(frames) => (None, frames.times.end()),
            Self::Levels(levels) => (None, levels.times.end()),
        }
    }
}

/// An export being written.
struct Writing {
    file: File,
    body: Body,
    /// The metadata records, which stand behind the messages.
    metadata: Vec<notes::Note>,
}

impl Writer for Writing {
    fn block(&mut self, block: BlockOwned) -> Result<()> {
        self.body.block(block.data, &mut self.file)
    }

    fn end(&mut self) -> Result<End> {
        let (gaps, losses) = self.body.end();
        self.metadata.extend(gaps);
        for (name, entries) in &self.metadata {
            self.file.out.metadata(name, entries).map_err(failed)?;
        }
        self.file.out.finish().map_err(failed)?;
        Ok(End::Done { losses })
    }
}
