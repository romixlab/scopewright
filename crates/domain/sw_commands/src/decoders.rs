//! What `library` answers of the decoders: those the app links (DEC-1), then the session's scripts (DEC-6).

use crate::process::Process;
use crate::state::Session;
use core::fmt;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_api_types::{LimitError, SessionId};
use sw_decode::{About, DecoderKind, Halt, Params, Port, as_script, script_id, script_of};
use sw_library_api::{
    DECODERS_MAX, DESCRIPTION_MAX, DecoderDetailOwned, DecoderInfoOwned, ID_MAX, LibraryError, NAME_MAX, PARAMS_MODEL_MAX, PORTS_MAX,
    PortInfoOwned,
};
use sw_script::{FaultKind, Go, Limits};
use sw_script_api::{ScriptId, ScriptInfoOwned, ScriptTextOwned, ScriptUse};
use sw_session_host::calls::cut;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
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
    /// What compiles it stopped, died or passed a limit: the same text may compile the next time.
    Failed(String),
}

impl fmt::Display for Unready {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone => f.write_str("there is no such decoder script"),
            Self::Waits => f.write_str("the script waits for a first Run"),
            Self::NoLanguage => f.write_str("this app has no language for scripts"),
            Self::Faulty(why) | Self::Failed(why) => f.write_str(why),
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
    let kind = kind.map_err(|fault| match fault.kind {
        FaultKind::Script => Unready::Faulty(fault.to_string()),
        FaultKind::Stopped | FaultKind::Limit | FaultKind::Died => Unready::Failed(fault.to_string()),
    })?;
    Ok(as_script(kind, info.script.0, &info.name))
}

/// What a text came to: its decoder's name, ports and parameters, or why it does not compile.
type Compiled = Result<(About, Params), String>;

/// What the decoder scripts of a session came to, each with the text it was compiled from: whoever asks again for the
/// same text compiles nothing. At most one entry a script the session has.
#[derive(Default)]
pub(crate) struct Details {
    kept: Mutex<BTreeMap<ScriptId, (ScriptTextOwned, Compiled)>>,
}

impl Details {
    /// What `text` came to, when it was compiled last. The whole text is compared: another project has the same ids.
    fn of(&self, text: &ScriptTextOwned) -> Option<Compiled> {
        let kept = locked(&self.kept);
        kept.get(&text.info.script).filter(|(of, _)| of == text).map(|(_, compiled)| compiled.clone())
    }

    /// Keeps what `text` came to, and drops what is of scripts not in `all`.
    fn keep(&self, text: ScriptTextOwned, compiled: Compiled, all: &[ScriptInfoOwned]) {
        let mut kept = locked(&self.kept);
        kept.retain(|script, _| all.iter().any(|one| one.script == *script));
        kept.insert(text.info.script, (text, compiled));
    }
}

/// The decoders the app links, by their ids, then those `session` has as scripts.
pub(crate) fn list(process: &Process, session: SessionId) -> Result<Vec<DecoderInfoOwned>, CallError<LibraryError>> {
    let linked = sw_decode::decoders();
    let scripts = process.scripts.of_use(session, ScriptUse::Decoder);
    if linked.len().saturating_add(scripts.len()) > DECODERS_MAX {
        return Err(too_many(DECODERS_MAX));
    }
    linked.iter().map(|kind| info(&kind.about)).chain(scripts.iter().map(script_info)).collect()
}

/// The decoder `id` of `session` with its inputs, outputs and parameters; one that is a script is compiled for it, once a
/// text.
pub(crate) async fn detail(process: &Arc<Process>, session: &Session, id: &str) -> Result<DecoderDetailOwned, CallError<LibraryError>> {
    let Some(script) = script_of(id) else {
        let kind = sw_decode::decoder(id).ok_or(CallError::Api(LibraryError::UnknownDecoder))?;
        return detail_of(&kind.about, kind.params());
    };
    let text = process
        .scripts
        .script(session.id, ScriptId(script))
        .ok_or(CallError::Api(LibraryError::UnknownDecoder))?;
    let compiled = if let Some(kept) = session.decoders.of(&text) {
        kept
    } else {
        let (held, of) = (Arc::clone(process), text.clone());
        let compile = move || of_text(&held, &of, &Halt::default()).map(|kind| (kind.params(), kind.about));
        let compiled = match blocking(&*session.tasks, "sw-decoder", compile).await? {
            Ok((params, about)) => Ok((about, params)),
            Err(Unready::Faulty(why)) => Err(why),
            Err(Unready::Gone) => return Err(CallError::Api(LibraryError::UnknownDecoder)),
            Err(why) => return Err(Error::unavailable(why.to_string()).into()),
        };
        let all = process.scripts.of_use(session.id, ScriptUse::Decoder);
        session.decoders.keep(text, compiled.clone(), &all);
        compiled
    };
    let (about, params) = compiled.map_err(Error::unavailable)?;
    detail_of(&about, params)
}

fn detail_of(about: &About, params: Params) -> Result<DecoderDetailOwned, CallError<LibraryError>> {
    Ok(DecoderDetailOwned {
        info: info(about)?,
        inputs: ports(&about.inputs)?,
        outputs: ports(&about.outputs)?,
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

fn info(about: &About) -> Result<DecoderInfoOwned, CallError<LibraryError>> {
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
