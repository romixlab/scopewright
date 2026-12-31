//! An attached decoder as its project keeps it (DEC-12): what is written down of it, and what of that is taken back.
//!
//! It says what decodes and what that reads. That a person allowed a script to run is never in it.

use crate::attached::{Decoders, Entry, Made, ROLE, is_of};
use crate::host::SessionHost;
use std::sync::Arc;
use sw_api_types::SourceRefOwned;
use sw_decode::{About, DecoderKind, ItemType, Shape, Source, Wire, WireError, check_wires, ports_for};
use sw_items::attached_decoder::{
    AttachedDecoderOwned, KEPT_OUTPUTS_MAX, KeptDecoderOwned, KeptLineOwned, KeptOutputOwned, KeptSourceOwned, KeptTypeOwned,
};
use sw_session_api::{AttachmentId, DecoderParamsOwned};
use sw_session_host::calls::cut;
use sw_session_host::lock::locked;
use ww_api::prelude::MaxLen;
use ww_si::Index;

/// `text`, cut where it is longer than `MAX` bytes.
fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(cut(text, MAX).to_owned()).expect("cut to the maximum")
}

/// `list`, cut where it is longer than `MAX`.
fn list<T, const MAX: usize>(list: impl Iterator<Item = T>) -> MaxLen<Vec<T>, MAX> {
    let list: Vec<T> = list.take(MAX).collect();
    MaxLen::new(list).unwrap_or_else(|_more| unreachable!("cut to the maximum"))
}

fn item(of: &ItemType) -> KeptTypeOwned {
    KeptTypeOwned { krate: text(&of.krate), path: text(&of.path) }
}

/// The decoder with the `id` and `params` it was attached with, or made from a file.
pub(crate) fn decoder((id, params): (&str, Option<&DecoderParamsOwned>), made: Option<&Made>) -> KeptDecoderOwned {
    match made {
        Some(made) => KeptDecoderOwned::File {
            file: text(&made.file),
            lanes: list(made.lanes.iter().map(|lane| text(lane))),
        },
        None => KeptDecoderOwned::Named {
            id: text(id),
            params_hash: params.map(|params| params.type_hash).unwrap_or_default(),
            params: list(params.into_iter().flat_map(|params| params.bytes.iter().copied())),
        },
    }
}

/// The attachment `id` of `decoder`, which reads `inputs` over `wires` as `kind` takes them.
pub(crate) fn form(
    (id, decoder): (AttachmentId, KeptDecoderOwned),
    kind: &DecoderKind,
    (inputs, wires): (&[SourceRefOwned], &[Wire]),
) -> AttachedDecoderOwned {
    let ports = ports_for(&kind.about, inputs.len());
    let source = |(source, port): (&SourceRefOwned, &sw_decode::Port)| KeptSourceOwned {
        role: text(source.role.0.as_str()),
        path: text(source.path.as_str()),
        item: item(&port.item),
    };
    let line = |wire: &Wire| {
        let line = kind.about.lines.get(usize::from(wire.line.get()))?;
        Some(KeptLineOwned {
            line: text(line.name),
            source: wire.source,
            channel: wire.channel,
        })
    };
    AttachedDecoderOwned {
        number: id.0,
        decoder,
        name: text(&kind.about.name),
        sources: list(inputs.iter().zip(ports.iter()).map(source)),
        lines: list(wires.iter().filter_map(line)),
        outputs: outputs(kind),
    }
}

/// What `kind` writes.
fn outputs(kind: &DecoderKind) -> MaxLen<Vec<KeptOutputOwned>, KEPT_OUTPUTS_MAX> {
    list(kind.about.outputs.iter().map(|output| KeptOutputOwned {
        name: text(&output.name),
        item: item(&output.item),
        is_held: output.shape == Shape::Held,
    }))
}

/// The sources `kept` reads, as the tracks of a run name them.
pub(crate) fn sources(kept: &AttachedDecoderOwned) -> Vec<Source> {
    let source = |source: &KeptSourceOwned| Source {
        role: source.role.as_str().to_owned(),
        path: source.path.as_str().to_owned(),
    };
    kept.sources.iter().map(source).collect()
}

/// The lines of `kept` as wires of the decoder `about`, or why they do not fit it.
pub(crate) fn wires(kept: &AttachedDecoderOwned, about: &About) -> Result<Vec<Wire>, WireError> {
    let wire = |line: &KeptLineOwned| {
        let place = about.lines.iter().position(|has| has.name == line.line.as_str());
        let place = place.and_then(|place| u8::try_from(place).ok());
        Ok(Wire {
            line: place.map(Index::new).ok_or_else(|| WireError::NoSuchLine { name: line.line.as_str().to_owned() })?,
            source: line.source,
            channel: line.channel,
        })
    };
    if about.lines.is_empty() && !kept.lines.is_empty() {
        return Err(WireError::NoLines);
    }
    let wires = kept.lines.iter().map(wire).collect::<Result<Vec<_>, WireError>>()?;
    check_wires(about, &wires, kept.sources.len())?;
    Ok(wires)
}

/// The number of the decoder whose outputs have the role `of`: 3 of `decoder-3`.
pub(crate) fn number(of: &str) -> Option<u32> {
    of.strip_prefix(ROLE)?.parse().ok()
}

impl Entry {
    /// It as the project keeps it, with what it is called and writes now.
    fn written(&self) -> AttachedDecoderOwned {
        let kept = self.kept.clone();
        // the place of one that is off knows no more than the project does
        let kind = self.shared.kind();
        AttachedDecoderOwned { name: text(&kind.about.name), outputs: outputs(&kind), ..kept }
    }
}

impl Decoders {
    /// The decoder `id` attached in `session` as its project keeps it, led by those it reads from that the project does not
    /// keep yet.
    pub fn to_keep(&self, session: &Arc<dyn SessionHost>, id: AttachmentId) -> Vec<AttachedDecoderOwned> {
        let attached = locked(&self.attached);
        let find = |id: u32| attached.iter().find(|entry| entry.id.0 == id && is_of(entry, session));
        let mut found: Vec<AttachedDecoderOwned> = Vec::new();
        let mut next = vec![id.0];
        // a chain has an end, and each decoder is looked at once
        while let Some(number) = next.pop() {
            let is_new = found.iter().all(|kept| kept.number != number);
            let Some(entry) = find(number).filter(|entry| is_new && (number == id.0 || !entry.is_kept)) else {
                continue;
            };
            next.extend(entry.sources.iter().filter_map(|source| self::number(&source.role)));
            found.push(entry.written());
        }
        found.reverse();
        found
    }

    /// Notes that the project of `session` keeps the decoders of `numbers`.
    pub fn note_kept(&self, session: &Arc<dyn SessionHost>, numbers: &[u32]) {
        let mut attached = locked(&self.attached);
        for entry in attached.iter_mut().filter(|entry| is_of(entry, session) && numbers.contains(&entry.id.0)) {
            entry.is_kept = true;
        }
    }
}
