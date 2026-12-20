//! What a sound card's input recorded onto a run says of itself (DEV-19), as the same sound item a file's run keeps
//! (FILE-6): the lane shows a take as it shows a file, its line `sound · WASAPI · 192 kHz · 24-bit · 2 channels`.
//!
//! The recorder keeps the endpoint's whole source in the run's settings; this item is the part the lane reads: the
//! format as the device delivered it, the backend in the container's place, and as tags what the person must see of the
//! card: its endpoint, device, USB id and driver, its gain stage and mute at the open, and the setup the person gave.

use crate::source::cut;
use eventfull_audio_in::{Container, SampleKind, SourceOwned};
use sw_items::sound::{FORMAT_NAME_MAX, SampleFormat, SoundSourceOwned, SoundTagOwned, TAG_NAME_MAX, TAG_VALUE_MAX, TAGS_MAX};
use ww_api::prelude::MaxLen;
use ww_si::Hz;

/// The codec of every sound card's take: samples as the device delivered them.
const CODEC: &str = "PCM";

/// What the take of a sound card's input with `source` says of itself; its length is not known while it runs. `None`
/// for a sample kind newer than this build, which the recorder refuses before a take starts.
pub fn card_source(source: &SourceOwned) -> Option<SoundSourceOwned> {
    let format = &source.stream.format;
    let tags = card_tags(source).into_iter().take(TAGS_MAX).map(|(name, value)| SoundTagOwned {
        name: cut::<TAG_NAME_MAX>(&name),
        value: cut::<TAG_VALUE_MAX>(&value),
    });
    Some(SoundSourceOwned {
        rate: Hz::new(format.rate.get()),
        channels: format.channels,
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

/// The tags of a take of `source`, name and value, in the order the lane shows them.
fn card_tags(source: &SourceOwned) -> Vec<(String, String)> {
    let endpoint = &source.endpoint;
    let mut tags = vec![
        ("endpoint".to_owned(), endpoint.name.clone()),
        ("device".to_owned(), endpoint.device.clone()),
        ("endpoint id".to_owned(), endpoint.id.clone()),
    ];
    if let Some(usb) = &endpoint.usb {
        tags.push(("USB id".to_owned(), format!("{:04x}:{:04x}", usb.vendor, usb.product)));
    }
    if let Some(driver) = &endpoint.driver {
        tags.push(("driver".to_owned(), format!("{} {} ({})", driver.provider, driver.version, driver.service)));
    }
    tags.push(("channel mask".to_owned(), format!("{:#x}", source.stream.format.mask.bits)));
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
