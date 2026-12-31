//! The file of what is remembered of each device, as JSON.

use super::{Inputs, KEPT_INPUTS_MAX, KeptInput, KeptInputsError as Error};
use eventfull_audio_in::{ChannelSetupOwned, Gain, InputKind, SetupOwned};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::Path;
use sw_api::sw_camera_api::{CameraSetUp, CameraSize};
use sw_api::sw_session_api::{InputBlock, InputFormat, InputRate, TakeLayoutOwned, TakeOnto, TakeSpread};
use wire_weaver::shrink_wrap::MaxLen;
use ww_si::exact_units::Index;
use ww_si::{Bytes, Count, Nanos};

/// What the file says it is.
const FORMAT: &str = "scopewright-sources";
/// The version of the file's form.
const FORMAT_VERSION: u32 = 1;
/// Longest file read.
const FILE_MAX: Bytes<u64> = Bytes::new(4 << 20);

/// The file as JSON.
#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    /// What is kept of each device, by its key: a [Kept], read apart from the others.
    sources: BTreeMap<String, Value>,
}

/// What a file holds.
#[derive(Default)]
pub(super) struct Held {
    pub(super) inputs: Inputs,
    /// The entries that do not read, as they are in the file: they are written back.
    pub(super) unread: BTreeMap<String, Value>,
}

/// What is kept of a device.
#[derive(Serialize, Deserialize)]
struct Kept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// A track for each channel, not one for all.
    #[serde(default)]
    track_each: bool,
    /// Each recording on tracks of its own, not the last one's.
    #[serde(default)]
    new_tracks: bool,
    /// The channels left out, counted from 0.
    #[serde(default)]
    channels_off: Vec<u16>,
    /// The paths of the inputs ticked.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    ticked: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    records_at: Option<KeptFormat>,
    /// Its recordings share it with other programs.
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    shared: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gain_knob: Option<bool>,
    /// The set-up of each channel, from the first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    set_up: Vec<KeptChannel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    camera: Option<KeptCamera>,
}

/// What was chosen for a camera; what is left out is left to it.
#[derive(Serialize, Deserialize, Clone, Copy)]
struct KeptCamera {
    /// The width and the height of the picture, in pixels.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    size: Option<(u32, u32)>,
    /// Frames a second, in thousandths.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "rate_thousandths")]
    rate: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(rename = "exposure_ns")]
    exposure: Option<u64>,
    #[serde(default, skip_serializing_if = "core::ops::Not::not")]
    keeps_rate: bool,
}

impl KeptCamera {
    fn of(set_up: &CameraSetUp) -> Self {
        Self {
            size: set_up.size.map(|size| (size.width, size.height)),
            rate: set_up.rate,
            exposure: set_up.exposure.map(Nanos::get),
            keeps_rate: set_up.keeps_rate,
        }
    }

    fn set_up(self) -> CameraSetUp {
        CameraSetUp {
            size: self.size.map(|(width, height)| CameraSize { width, height }),
            rate: self.rate,
            exposure: self.exposure.map(Nanos::new),
            keeps_rate: self.keeps_rate,
        }
    }
}

/// The rate, bits and blocks an input was used at.
#[derive(Serialize, Deserialize)]
struct KeptFormat {
    /// Samples a second, in thousandths of a hertz.
    #[serde(rename = "rate_millihertz")]
    rate: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bits: Option<u8>,
    #[serde(default)]
    block: KeptBlock,
}

/// The blocks the samples come in.
#[derive(Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
enum KeptBlock {
    #[default]
    Default,
    Shortest,
    /// This long, in nanoseconds.
    Nanoseconds(u64),
}

/// The set-up of one channel; what is left out was not given.
#[derive(Serialize, Deserialize)]
struct KeptChannel {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    input: Option<KeptKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    gain_db: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    phantom: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pad: Option<bool>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    note: String,
}

/// What a channel's input is set to take.
#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
enum KeptKind {
    Mic,
    Line,
    Instrument,
}

impl Kept {
    fn of(input: &KeptInput) -> Self {
        let layout = &input.layout;
        Self {
            name: input.name.clone(),
            track_each: layout.spread == TakeSpread::Apart,
            new_tracks: layout.onto == TakeOnto::New,
            channels_off: layout.off.iter().map(|channel| channel.get()).collect(),
            ticked: input.ticked.clone(),
            records_at: input.format.as_ref().map(KeptFormat::of),
            shared: input.is_shared,
            gain_knob: input.has_knob,
            set_up: input.setup.channels.iter().map(KeptChannel::of).collect(),
            camera: input.camera.as_ref().map(KeptCamera::of),
        }
    }

    fn input(self) -> Result<KeptInput, Error> {
        let off = self.channels_off.iter().copied().map(Index::new).collect();
        let layout = TakeLayoutOwned {
            spread: if self.track_each { TakeSpread::Apart } else { TakeSpread::Together },
            onto: if self.new_tracks { TakeOnto::New } else { TakeOnto::Last },
            off: MaxLen::new(off).map_err(|e| Error::NotKept(format!("too many channels off: {e:?}")))?,
        };
        let setup = SetupOwned {
            channels: self.set_up.into_iter().map(KeptChannel::channel).collect::<Result<_, _>>()?,
        };
        setup.check().map_err(|e| Error::NotKept(e.to_string()))?;
        Ok(KeptInput {
            name: self.name,
            layout,
            ticked: self.ticked,
            format: self.records_at.map(KeptFormat::format),
            is_shared: self.shared,
            has_knob: self.gain_knob,
            setup,
            camera: self.camera.map(KeptCamera::set_up),
        })
    }
}

impl KeptFormat {
    fn of(format: &InputFormat) -> Self {
        Self {
            rate: format.rate.get(),
            bits: format.bits.map(Count::get),
            block: match format.block {
                InputBlock::Default | InputBlock::Unknown(_) => KeptBlock::Default,
                InputBlock::Shortest => KeptBlock::Shortest,
                InputBlock::Asked { length } => KeptBlock::Nanoseconds(length.get()),
            },
        }
    }

    fn format(self) -> InputFormat {
        InputFormat {
            rate: InputRate::new(self.rate),
            bits: self.bits.map(Count::new),
            block: match self.block {
                KeptBlock::Default => InputBlock::Default,
                KeptBlock::Shortest => InputBlock::Shortest,
                KeptBlock::Nanoseconds(length) => InputBlock::Asked { length: Nanos::new(length) },
            },
        }
    }
}

impl KeptChannel {
    fn of(channel: &ChannelSetupOwned) -> Self {
        Self {
            input: match channel.input {
                InputKind::NotGiven | InputKind::Unknown(_) => None,
                InputKind::Mic => Some(KeptKind::Mic),
                InputKind::Line => Some(KeptKind::Line),
                InputKind::Instrument => Some(KeptKind::Instrument),
            },
            gain_db: channel.gain.map(Gain::get),
            phantom: channel.phantom,
            pad: channel.pad,
            note: channel.note.clone(),
        }
    }

    fn channel(self) -> Result<ChannelSetupOwned, Error> {
        let gain = self.gain_db.map(Gain::try_new).transpose();
        Ok(ChannelSetupOwned {
            input: self.input.map_or(InputKind::NotGiven, |kind| match kind {
                KeptKind::Mic => InputKind::Mic,
                KeptKind::Line => InputKind::Line,
                KeptKind::Instrument => InputKind::Instrument,
            }),
            gain: gain.map_err(|e| Error::NotKept(e.to_string()))?,
            phantom: self.phantom,
            pad: self.pad,
            note: self.note,
        })
    }
}

/// The bytes of `file`, shorter than [FILE_MAX]; `None` while there is no file.
fn text(file: &Path) -> Result<Option<Vec<u8>>, Error> {
    let opened = match std::fs::File::open(file) {
        Ok(opened) => opened,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(Error::Io(e)),
    };
    let mut text = Vec::new();
    opened.take(FILE_MAX.get()).read_to_end(&mut text).map_err(Error::Io)?;
    if text.len() as u64 >= FILE_MAX.get() {
        return Err(Error::NotKept(format!("{} bytes or longer", FILE_MAX.get())));
    }
    Ok(Some(text))
}

/// What `file` holds; nothing while there is no file. An entry that does not read keeps no other from being read.
pub(super) fn read(file: &Path) -> Result<Held, Error> {
    let Some(text) = text(file)? else {
        return Ok(Held::default());
    };
    let file: File = serde_json::from_slice(&text).map_err(|e| Error::NotKept(e.to_string()))?;
    if file.format != FORMAT || file.version != FORMAT_VERSION {
        return Err(Error::NotKept(format!("{} version {}", file.format, file.version)));
    }
    if usize::try_from(KEPT_INPUTS_MAX).is_ok_and(|max| file.sources.len() > max) {
        return Err(Error::TooMany);
    }
    let mut held = Held::default();
    for (key, entry) in file.sources {
        match Kept::deserialize(&entry).ok().and_then(|kept| kept.input().ok()) {
            Some(input) => drop(held.inputs.insert(key, input)),
            None => drop(held.unread.insert(key, entry)),
        }
    }
    Ok(held)
}

/// Writes `held` to `file` in one step, over what it held. A device set anew takes the place of its entry that did not
/// read.
pub(super) fn write(file: &Path, held: Held) -> Result<(), Error> {
    let Held { inputs, unread: mut sources } = held;
    for (key, input) in &inputs {
        let entry = serde_json::to_value(Kept::of(input)).map_err(|e| Error::NotKept(e.to_string()))?;
        sources.insert(key.clone(), entry);
    }
    let whole = File { format: FORMAT.to_owned(), version: FORMAT_VERSION, sources };
    let mut text = serde_json::to_vec_pretty(&whole).map_err(|e| Error::NotKept(e.to_string()))?;
    text.push(b'\n');
    let folder = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(folder).map_err(Error::Io)?;
    let mut aside = tempfile::Builder::new().prefix(".").tempfile_in(folder).map_err(Error::Io)?;
    aside.write_all(&text).map_err(Error::Io)?;
    aside.as_file().sync_all().map_err(Error::Io)?;
    aside.persist(file).map_err(|e| Error::Io(e.error))?;
    Ok(())
}
