//! What `library` answers of the decoders: those the app links (DEC-1), then the session's scripts (DEC-6).

use crate::calls::cut;
use crate::host::blocking;
use crate::process::Process;
use crate::state::Session;
use core::fmt;
use std::sync::Arc;
use sw_api_types::{LimitError, SessionId};
use sw_decode::{DecoderKind, Halt, Port, as_script, script_id, script_of};
use sw_library_api::{
    DECODERS_MAX, DESCRIPTION_MAX, DecoderDetailOwned, DecoderInfoOwned, ID_MAX, LibraryError, NAME_MAX, PARAMS_MODEL_MAX, PORTS_MAX,
    PortInfoOwned,
};
use sw_script::{Go, Limits};
use sw_script_api::{ScriptId, ScriptInfoOwned, ScriptTextOwned, ScriptUse};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// Why the text of a script decodes nothing now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unready {
    /// There is no such script, or it is no decoder.
    Gone,
    /// Nobody ran it yet since it came or changed.
    Waits,
    /// The app has no language for scripts.
    NoLanguage,
    /// The text does not compile.
    Faulty(String),
}

impl fmt::Display for Unready {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("there is no such decoder script"),
            Self::Waits => f.write_str("the script waits for a first Run"),
            Self::NoLanguage => f.write_str("this app has no language for scripts"),
            Self::Faulty(why) => f.write_str(why),
        }
    }
}

/// The decoder that `text` is, which runs until `halt` is asked. Compiles: not for a thread that serves calls.
pub(crate) fn of_text(process: &Process, text: &ScriptTextOwned, halt: &Halt) -> Result<DecoderKind, Unready> {
    let info = &text.info;
    if info.used_as != ScriptUse::Decoder {
        return Err(Unready::Gone);
    }
    if info.waits {
        return Err(Unready::Waits);
    }
    let language = process.scripts.language().ok_or(Unready::NoLanguage)?;
    let halt = halt.clone();
    let go = Arc::new(move || if halt.is_any() { Go::End } else { Go::On });
    let kind = language.decoder(&info.name, &text.text, &Limits::default(), go);
    let kind = kind.map_err(|fault| Unready::Faulty(fault.to_string()))?;
    Ok(as_script(kind, info.script.0, &info.name))
}

/// The decoders the app links, by their ids, then those `session` has as scripts.
pub(crate) fn list(process: &Process, session: SessionId) -> Result<Vec<DecoderInfoOwned>, CallError<LibraryError>> {
    let linked = sw_decode::decoders();
    let scripts = process.scripts.of_use(session, ScriptUse::Decoder);
    if linked.len().saturating_add(scripts.len()) > DECODERS_MAX {
        return Err(too_many(DECODERS_MAX));
    }
    linked.iter().map(|kind| info(kind)).chain(scripts.iter().map(script_info)).collect()
}

/// The decoder `id` of `session` with its inputs, outputs and parameters; one that is a script is compiled for it.
pub(crate) async fn detail(process: &Arc<Process>, session: &Session, id: &str) -> Result<DecoderDetailOwned, CallError<LibraryError>> {
    let Some(script) = script_of(id) else {
        let kind = sw_decode::decoder(id).ok_or(CallError::Api(LibraryError::UnknownDecoder))?;
        return detail_of(&kind);
    };
    let text = process
        .scripts
        .script(session.id, ScriptId(script))
        .ok_or(CallError::Api(LibraryError::UnknownDecoder))?;
    let held = Arc::clone(process);
    let kind = blocking(&*session.tasks, "sw-decoder", move || of_text(&held, &text, &Halt::default())).await?;
    detail_of(&kind.map_err(|why| match why {
        Unready::Gone => CallError::Api(LibraryError::UnknownDecoder),
        why => Error::unavailable(why.to_string()).into(),
    })?)
}

fn detail_of(kind: &DecoderKind) -> Result<DecoderDetailOwned, CallError<LibraryError>> {
    let params = kind.params();
    Ok(DecoderDetailOwned {
        info: info(kind)?,
        inputs: ports(&kind.about.inputs)?,
        outputs: ports(&kind.about.outputs)?,
        params_hash: params.hash,
        params_model: MaxLen::new(params.model).or(Err(too_many(PARAMS_MODEL_MAX)))?,
    })
}

/// A decoder script as the list shows it, not compiled for that.
fn script_info(script: &ScriptInfoOwned) -> Result<DecoderInfoOwned, CallError<LibraryError>> {
    let about = if script.waits {
        "A script of this session. It waits for a first Run."
    } else {
        "A script of this session."
    };
    Ok(DecoderInfoOwned {
        id: MaxLen::new(script_id(script.script.0)).or(Err(too_many(ID_MAX)))?,
        name: text(&script.name)?,
        description: text::<DESCRIPTION_MAX>(about)?,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_script_waits_for_is_said() {
        assert_eq!(Unready::Waits.to_string(), "the script waits for a first Run");
        assert_eq!(Unready::Faulty("line 3: no".to_owned()).to_string(), "line 3: no");
    }
}
