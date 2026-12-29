//! What a sound card's input recorded onto a run says of itself (DEV-19), as the same sound item a file's run keeps
//! (FILE-6): the lane shows a take as it shows a file, its line `sound · WASAPI · 192 kHz · 24-bit · 2 channels`.
//!
//! The recorder keeps the endpoint's whole source in the run's settings; this item is the part the lane reads: the
//! format as the device delivered it, the backend in the container's place, and as tags what the person must see of the
//! card: the role it was under and which of its takes it is, its endpoint, device, USB id and driver, its gain stage
//! and mute at the open, and the setup the person gave.

use eventfull_audio_in::{Container, EndpointOwned, Mode, SampleKind, SourceOwned};
use eventfull_core::RunRecordOwned;
use exact_units::Count;
use exact_units::units::{Channel, Item};
use sw_items::sound::{FORMAT_NAME_MAX, SampleFormat, SoundSourceOwned, SoundTagOwned, TAG_NAME_MAX, TAG_VALUE_MAX, TAGS_MAX};
use sw_sound_files::source::cut;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::DeserializeShrinkWrapOwned;
use ww_si::Hz;

/// The codec of every sound card's take: samples as the device delivered them.
const CODEC: &str = "PCM";

/// The tag of the role a take was recorded under.
const ROLE_TAG: &str = "role";

/// The tag of a take's number among its role's.
const TAKE_TAG: &str = "take";

/// What a take says that was recorded beside other programs (REC-23).
const SHARED: &str = "shared: the system may have resampled and changed the samples";

/// The sound card the run of `record` was recorded from, where it was then; `None` for a run that is no recording of one.
pub fn card_of(record: &RunRecordOwned) -> Option<EndpointOwned> {
    let settings = record.settings.as_ref()?;
    if settings.ty.krate.crate_id != eventfull_audio_in::CRATE.crate_id || settings.ty.path != "Source" {
        return None;
    }
    Some(SourceOwned::from_ww_bytes_owned(&settings.value).ok()?.endpoint)
}

/// Which take of which role a recording is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TakeName {
    /// The role its card was under.
    pub role: String,
    /// Which of the role's takes it is, counted from 1.
    pub number: Count<Item, u32>,
}

impl TakeName {
    /// Which take the run whose item is `source` is; `None` for a file's, and for a take recorded before its number was
    /// kept.
    pub fn of(source: &SoundSourceOwned) -> Option<Self> {
        let tag = |name: &str| source.tags.iter().find(|tag| tag.name.as_str() == name).map(|tag| tag.value.as_str());
        let number = tag(TAKE_TAG)?.parse().ok()?;
        Some(Self { role: tag(ROLE_TAG)?.to_owned(), number: Count::new(number) })
    }
}

/// What the take `name` of a sound card's input with `source` says of itself, each of its tracks holding `channels` of
/// the card's; its length is not known while it runs.
/// `None` for a sample kind newer than this build, which the recorder refuses before a take starts.
pub fn card_source(source: &SourceOwned, name: &TakeName, channels: Count<Channel, u16>) -> Option<SoundSourceOwned> {
    let format = &source.stream.format;
    let tags = card_tags(source, name).into_iter().take(TAGS_MAX).map(|(tag, value)| SoundTagOwned {
        name: cut::<TAG_NAME_MAX>(&tag),
        value: cut::<TAG_VALUE_MAX>(&value),
    });
    Some(SoundSourceOwned {
        rate: Hz::new(format.rate.get()),
        channels,
        format: sample_format(format.kind, format.container)?,
        bits: Some(format.valid),
        samples: None,
        container: cut::<FORMAT_NAME_MAX>(&source.stream.backend),
        codec: cut::<FORMAT_NAME_MAX>(CODEC),
        tags: MaxLen::new(tags.collect::<Vec<_>>().into()).expect("at most TAGS_MAX tags taken"),
    })
}

/// The sample format of samples of `kind` in `container`, `None` for a kind newer than this build.
fn sample_format(kind: SampleKind, container: Container) -> Option<SampleFormat> {
    Some(match (kind, container.get()) {
        (SampleKind::Int, 8) => SampleFormat::Int8,
        (SampleKind::Int, 16) => SampleFormat::Int16,
        (SampleKind::Int, 24) => SampleFormat::Int24,
        (SampleKind::Float, 64) => SampleFormat::Float64,
        (SampleKind::Float, _) => SampleFormat::Float32,
        (SampleKind::Int, _) => SampleFormat::Int32,
        (SampleKind::Unknown(_), _) => return None,
    })
}

/// The tags of the take `name` of `source`, name and value, in the order the lane shows them.
fn card_tags(source: &SourceOwned, name: &TakeName) -> Vec<(String, String)> {
    let endpoint = &source.endpoint;
    let mut tags = vec![
        (ROLE_TAG.to_owned(), name.role.clone()),
        (TAKE_TAG.to_owned(), name.number.get().to_string()),
        ("endpoint".to_owned(), endpoint.name.clone()),
        ("device".to_owned(), endpoint.device.clone()),
        ("endpoint id".to_owned(), endpoint.id.clone()),
    ];
    if let Some(usb) = &endpoint.usb {
        tags.push(("USB device".to_owned(), usb.to_string()));
    }
    if let Some(driver) = &endpoint.driver {
        tags.push(("driver".to_owned(), format!("{} {} ({})", driver.provider, driver.version, driver.service)));
    }
    tags.push(("channel mask".to_owned(), format!("{:#x}", source.stream.format.mask.bits)));
    if source.stream.mode == Mode::Shared {
        tags.push(("recorded".to_owned(), SHARED.to_owned()));
    }
    if let Some(volume) = &source.volume {
        tags.push(("device gain".to_owned(), format!("{} dB", volume.master.get())));
    }
    if let Some(mute) = source.mute {
        tags.push(("muted".to_owned(), if mute { "yes" } else { "no" }.to_owned()));
    }
    if let Some(setup) = &source.setup {
        for (index, channel) in setup.channels.iter().enumerate() {
            tags.push((format!("input {}", index.saturating_add(1)), channel.to_string()));
        }
    }
    if !source.note.is_empty() {
        tags.push(("note".to_owned(), source.note.clone()));
    }
    tags
}
