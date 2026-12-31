//! The decoder in the place of one that a project keeps and this app does not run now (DEC-12): it says what the kept one reads
//! and wrote, and decodes nothing.

use std::borrow::Cow;
use std::sync::Arc;
use sw_decode::{About, BadParams, Decoder, DecoderKind, ItemType, MakeDecoder, Params, Port, Shape};
use sw_items::attached_decoder::{AttachedDecoderOwned, KeptDecoderOwned, KeptTypeOwned};

/// Makes no decoder.
struct Absent;

impl MakeDecoder for Absent {
    fn params(&self) -> Params {
        Params::default()
    }

    fn make(&self, _params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        Err(BadParams("the decoder is not there".to_owned()))
    }
}

/// What stands for `kept` until its decoder can be made: one input for each of its sources, and the outputs it had.
pub(crate) fn absent(kept: &AttachedDecoderOwned) -> DecoderKind {
    let input = |(nth, item): (usize, &KeptTypeOwned)| Port {
        name: Cow::Owned(format!("source {}", nth + 1)),
        item: item_of(item),
        shape: Shape::Spans,
    };
    let outputs = kept.outputs.iter().map(|output| Port {
        name: Cow::Owned(output.name.as_str().to_owned()),
        item: item_of(&output.item),
        shape: if output.is_held { Shape::Held } else { Shape::Spans },
    });
    let about = About {
        id: Cow::Owned(id_of(&kept.decoder)),
        name: Cow::Owned(kept.name.as_str().to_owned()),
        description: Cow::Borrowed("A decoder that the project keeps and this app does not run now."),
        inputs: Cow::Owned(kept.sources.iter().map(|source| &source.item).enumerate().map(input).collect()),
        outputs: Cow::Owned(outputs.collect()),
        lines: &[],
    };
    DecoderKind::made(about, Arc::new(Absent))
}

/// The id of a decoder: for one made from a file its place.
fn id_of(decoder: &KeptDecoderOwned) -> String {
    match decoder {
        KeptDecoderOwned::Named { id, .. } => id.as_str().to_owned(),
        KeptDecoderOwned::File { file, .. } => file.as_str().to_owned(),
        KeptDecoderOwned::Unknown(_) => String::new(),
    }
}

fn item_of(item: &KeptTypeOwned) -> ItemType {
    ItemType {
        krate: Cow::Owned(item.krate.as_str().to_owned()),
        path: Cow::Owned(item.path.as_str().to_owned()),
        defined: None,
    }
}
