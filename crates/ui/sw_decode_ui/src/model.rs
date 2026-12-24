//! What the panel knows of the session's decoders, and its calls: one read of them all, attach and detach.

use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_library_api::{DecoderDetailOwned, DecoderInfoOwned, Library as _};
use sw_api::sw_session_api::{
    AttachmentId, DecodeRate, DecoderParamsOwned, JobInfoOwned, JobStateOwned, Jobs as _, Session as _, SourceInfoOwned, SourceKind, Sources as _,
};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;

/// The command the jobs of attached decoders are of.
const COMMAND: &str = "session.sources.attach_decoder";

/// The start of the role of a decoder's outputs, before the attachment's number.
const ROLE: &str = "decoder-";

/// The decoders and sources as last read.
#[derive(Debug, Clone, Default)]
pub(crate) struct Shown {
    /// The decoders the app has.
    pub(crate) decoders: Vec<DecoderDetailOwned>,
    /// Those that cannot be attached now, such as a script that waits for a first Run.
    pub(crate) unready: Vec<Unready>,
    /// What a decoder can read.
    pub(crate) sources: Vec<SourceInfoOwned>,
    /// The decoders attached, the oldest first.
    pub(crate) attached: Vec<Attachment>,
}

/// A decoder listed that cannot be attached now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unready {
    pub(crate) info: DecoderInfoOwned,
    /// Why.
    pub(crate) why: String,
}

/// A decoder attached.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Attachment {
    pub(crate) id: AttachmentId,
    /// Its outputs, by the names the sources have.
    pub(crate) outputs: Vec<String>,
    /// Its newest job; `None` when it had nothing to read yet.
    pub(crate) job: Option<JobInfoOwned>,
    /// How fast it decodes; `None` when it does not run.
    pub(crate) rate: Option<DecodeRate>,
}

/// What an answer brought.
pub(crate) enum Done {
    /// The decoders and sources, read.
    Read(Shown),
    /// What a command came to, in words.
    Sent(Result<String, String>),
}

/// What the person asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ask {
    /// This decoder on these sources, one for each input.
    Attach {
        decoder: String,
        name: String,
        hash: [u8; 8],
        inputs: Vec<SourceRefOwned>,
    },
    /// This attachment to end.
    Detach(AttachmentId),
}

impl Ask {
    /// The command's name among the panel's requests.
    pub(crate) fn request(&self) -> &'static str {
        match self {
            Self::Attach { .. } => "decoders.attach",
            Self::Detach(_) => "decoders.detach",
        }
    }
}

/// The name an attachment goes by in the session: `decoder-3`.
pub(crate) fn role(id: AttachmentId) -> String {
    format!("{ROLE}{}", id.0)
}

/// `source` as the panel names it: `pw0 i2c[0]`.
pub(crate) fn source_text(source: &SourceRefOwned) -> String {
    format!("{} {}", source.role.0.as_str(), source.path.as_str())
}

/// Reads the decoders, the sources and the jobs.
pub(crate) async fn read(api: Caller) -> Result<Done, Failed> {
    let cx = api.cx();
    let (library, session) = (api.library(), api.session());
    let (mut decoders, mut unready) = (Vec::new(), Vec::new());
    for info in library.decoders(&cx).await?.into_inner() {
        match library.decoder(&cx, info.id.clone()).await {
            Ok(decoder) => decoders.push(decoder),
            // a script that does not compile keeps no other decoder from the panel
            Err(why) if sw_decode::script_of(info.id.as_str()).is_some() => unready.push(Unready { info, why: why.to_string() }),
            Err(why) => return Err(why.into()),
        }
    }
    let sources = session.sources().list(&cx).await?.into_inner();
    let jobs = session.jobs().list(&cx).await?.into_inner();
    let (made, sources): (Vec<_>, Vec<_>) = sources.into_iter().partition(|source| source.kind == SourceKind::Decoded);
    let mut attached = attachments(&made, &jobs);
    for one in attached.iter_mut().filter(|one| one.job.as_ref().is_some_and(|job| job.state == JobStateOwned::Running)) {
        // one detached meanwhile has none
        one.rate = session.sources().decoder_rate(&cx, one.id).await.ok();
    }
    Ok(Done::Read(Shown {
        decoders,
        unready,
        sources,
        attached,
    }))
}

/// Does what `ask` says; the answer in words.
pub(crate) async fn send(api: Caller, ask: Ask) -> Done {
    let cx = api.cx();
    let session = api.session();
    let sources = session.sources();
    let sent = async {
        match ask {
            Ask::Attach { decoder, name, hash, inputs } => {
                let params = params(&decoder, hash)?;
                let decoder = MaxLen::new(decoder).map_err(|error| error.to_string())?;
                let inputs = MaxLen::new(inputs).map_err(|error| error.to_string())?;
                let attached = sources.attach_decoder(&cx, decoder, inputs, params).await.map_err(|error| error.to_string())?;
                Ok(format!("{name} is attached as {}.", role(attached.attachment)))
            }
            Ask::Detach(id) => {
                sources.detach_decoder(&cx, id).await.map_err(|error| error.to_string())?;
                Ok(format!("{} is detached.", role(id)))
            }
        }
    };
    Done::Sent(sent.await)
}

/// The parameters decoder `id` starts with, whose type has the hash `type_hash`.
// TODO(DEC-1): edited by their model, once a decoder takes any.
fn params(id: &str, type_hash: [u8; 8]) -> Result<DecoderParamsOwned, String> {
    if sw_decode::script_of(id).is_some() {
        // a script takes none
        let bytes = MaxLen::new(Vec::new()).map_err(|error| error.to_string())?;
        return Ok(DecoderParamsOwned { type_hash, bytes });
    }
    let kind = sw_decode::decoder(id).ok_or_else(|| format!("The app has no decoder {id}."))?;
    let bytes = MaxLen::new(kind.params().initial).map_err(|error| error.to_string())?;
    Ok(DecoderParamsOwned { type_hash, bytes })
}

/// The attachments whose outputs are `made`, each with its newest of `jobs`.
fn attachments(made: &[SourceInfoOwned], jobs: &[JobInfoOwned]) -> Vec<Attachment> {
    let mut all: Vec<Attachment> = Vec::new();
    for source in made {
        let number = source.source.role.0.as_str().strip_prefix(ROLE).and_then(|number| number.parse().ok());
        let Some(id) = number.map(AttachmentId) else { continue };
        let name = source.name.as_str().to_owned();
        match all.iter_mut().find(|attached| attached.id == id) {
            Some(attached) => attached.outputs.push(name),
            None => all.push(Attachment { id, outputs: vec![name], job: job_of(id, jobs), rate: None }),
        }
    }
    all.sort_by_key(|attached| attached.id.0);
    all
}

/// The newest of `jobs` of attachment `id`, one that failed or runs before one that is done.
fn job_of(id: AttachmentId, jobs: &[JobInfoOwned]) -> Option<JobInfoOwned> {
    let led = format!("{}:", role(id));
    let of = jobs.iter().filter(|job| job.path.as_str() == COMMAND && job.phase.as_str().starts_with(&led));
    of.max_by_key(|job| (rank(&job.state), job.id.0)).cloned()
}

/// How much the state of a job matters to who looks at its decoder.
fn rank(state: &JobStateOwned) -> u8 {
    match state {
        JobStateOwned::Done => 0,
        JobStateOwned::Cancelled => 1,
        JobStateOwned::Running => 2,
        JobStateOwned::Failed { .. } | JobStateOwned::Unknown(_) => 3,
    }
}

/// What `job` does now, without the attachment's name before it: `following live`.
pub(crate) fn doing(job: &JobInfoOwned) -> &str {
    let phase = job.phase.as_str();
    phase.split_once(": ").map_or(phase, |(_, doing)| doing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::{ActorId, RoleOwned};
    use sw_api::sw_session_api::JobId;

    fn made(role: &str, output: &str) -> SourceInfoOwned {
        SourceInfoOwned {
            source: SourceRefOwned {
                role: RoleOwned(MaxLen::new(role.to_owned()).expect("short")),
                path: MaxLen::new(output.to_owned()).expect("short"),
            },
            name: MaxLen::new(output.to_owned()).expect("short"),
            kind: SourceKind::Decoded,
            live: false,
            blocked: None,
            takes: None,
        }
    }

    fn job(id: u32, phase: &str, state: JobStateOwned) -> JobInfoOwned {
        JobInfoOwned {
            id: JobId(id),
            path: MaxLen::new(COMMAND.to_owned()).expect("short"),
            actor: ActorId(0),
            done: exact_units::Permille::new(500),
            phase: MaxLen::new(phase.to_owned()).expect("short"),
            state,
        }
    }

    #[test]
    fn outputs_of_one_decoder_are_one_attachment_with_its_own_job() {
        let made = [
            made("decoder-12", "messages"),
            made("decoder-1", "bytes"),
            made("decoder-1", "frames"),
        ];
        let jobs = [
            job(1, "decoder-1: reading", JobStateOwned::Running),
            job(2, "decoder-12: following live", JobStateOwned::Running),
        ];
        let all = attachments(&made, &jobs);
        let seen: Vec<_> = all.iter().map(|one| (one.id.0, one.outputs.len(), one.job.as_ref().map(doing))).collect();
        assert_eq!(seen, [(1, 2, Some("reading")), (12, 1, Some("following live"))]);
    }

    #[test]
    fn a_failure_is_not_hidden_by_a_later_run_that_was_read() {
        let failed = JobStateOwned::Failed {
            error: MaxLen::new("the decoder crashed".to_owned()).expect("short"),
        };
        let jobs = [
            job(1, "decoder-1: reading", failed.clone()),
            job(2, "decoder-1: reading", JobStateOwned::Done),
        ];
        assert_eq!(job_of(AttachmentId(1), &jobs).map(|job| job.state), Some(failed));
    }

    #[test]
    fn a_script_is_attached_without_parameters() {
        let params = params("script:7", [3; 8]).expect("no decoder of the app has that id");
        assert_eq!((params.type_hash, params.bytes.into_inner()), ([3; 8], Vec::new()));
        assert!(super::params("nothing", [0; 8]).is_err(), "any other id names a decoder of the app");
    }
}
