//! What `library` answers of the decoders the app links (DEC-1).

use crate::calls::cut;
use sw_api_types::LimitError;
use sw_decode::{DecoderKind, Port};
use sw_library_api::{
    DECODERS_MAX, DESCRIPTION_MAX, DecoderDetailOwned, DecoderInfoOwned, ID_MAX, LibraryError, NAME_MAX, PARAMS_MODEL_MAX, PORTS_MAX,
    PortInfoOwned,
};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The decoders, by their ids.
pub(crate) fn list() -> Result<Vec<DecoderInfoOwned>, CallError<LibraryError>> {
    let all = sw_decode::decoders();
    if all.len() > DECODERS_MAX {
        return Err(too_many(DECODERS_MAX));
    }
    all.iter().map(|kind| info(kind)).collect()
}

/// The decoder `id` with its inputs, outputs and parameters.
pub(crate) fn detail(id: &str) -> Result<DecoderDetailOwned, CallError<LibraryError>> {
    let kind = sw_decode::decoder(id).ok_or(CallError::Api(LibraryError::UnknownDecoder))?;
    let params = kind.params();
    Ok(DecoderDetailOwned {
        info: info(&kind)?,
        inputs: ports(&kind.about.inputs)?,
        outputs: ports(&kind.about.outputs)?,
        params_hash: params.hash,
        params_model: MaxLen::new(params.model).or(Err(too_many(PARAMS_MODEL_MAX)))?,
    })
}

fn info(kind: &DecoderKind) -> Result<DecoderInfoOwned, CallError<LibraryError>> {
    let about = &kind.about;
    Ok(DecoderInfoOwned {
        // a cut id would name no decoder
        id: MaxLen::new(about.id.clone().into_owned()).or(Err(too_many(ID_MAX)))?,
        name: text(&about.name)?,
        description: text::<DESCRIPTION_MAX>(&about.description)?,
    })
}

fn ports(of: &[Port]) -> Result<MaxLen<Vec<PortInfoOwned>, PORTS_MAX>, CallError<LibraryError>> {
    let ports = of.iter().map(|port| {
        Ok(PortInfoOwned {
            name: text(&port.name)?,
            item_type: text::<NAME_MAX>(&format!("{}::{}", port.item.krate, port.item.path))?,
        })
    });
    MaxLen::new(ports.collect::<Result<Vec<_>, CallError<LibraryError>>>()?).or(Err(too_many(PORTS_MAX)))
}

/// `text`, cut to `N` bytes.
fn text<const N: usize>(text: &str) -> Result<MaxLen<String, N>, CallError<LibraryError>> {
    MaxLen::new(cut(text, N).to_owned()).map_err(|error| Error::internal(error.to_string()).into())
}

fn too_many(max: usize) -> CallError<LibraryError> {
    CallError::Api(LibraryError::Limit {
        limit: LimitError::TooMany { max: u32::try_from(max).unwrap_or(u32::MAX) },
    })
}
