//! What the panel knows of the session's decoders, and its calls: one read of them all, attach and detach.

use crate::lanes::{self, Lane};
use crate::lines::{Pin, refused_line};
use crate::params::Given;
use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_library_api::{DecoderDetailOwned, DecoderInfoOwned, Library as _};
use sw_api::sw_session_api::{
    Attached, AttachmentId, DecodeRate, DecoderParamsOwned, JobInfoOwned, JobStateOwned, Jobs as _, LineWireOwned, Session as _,
    SessionError, SourceInfoOwned, SourceKind, Sources as _,
};
use sw_commands::Commands;
use sw_panels::Failed;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The command the jobs of attached decoders are of.
const COMMAND: &str = "session.sources.attach_decoder";

/// The start of the role of a decoder's outputs, before the attachment's number.
const ROLE: &str = "decoder-";

/// The decoders and sources as last read.
#[derive(Debug, Clone)]
pub(crate) struct Shown {
    /// The decoders the app has.
    pub(crate) decoders: Vec<DecoderDetailOwned>,
    /// Those that cannot be attached now, such as a script that waits for a first Run.
    pub(crate) unready: Vec<Unready>,
    /// What a decoder can read.
    pub(crate) sources: Vec<Offered>,
    /// The digital lanes a decoder of lines can read, or why they are not known; none while no decoder reads lines.
    pub(crate) lanes: Result<Vec<Lane>, String>,
    /// The decoders attached, the oldest first.
    pub(crate) attached: Vec<Attachment>,
}

/// A source that can be chosen for an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offered {
    pub(crate) source: SourceRefOwned,
    pub(crate) of: Origin,
}

/// Where a source comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Origin {
    /// A device that is connected.
    Device,
    /// What the session or its project holds.
    Stored,
    /// A decoder that is attached.
    Decoder {
        /// The type of its items; `None` for a decoder that the library does not list, such as one of a DBC file.
        item_type: Option<String>,
    },
}

impl Offered {
    /// Why an input of items of `item_type` does not take it; `None` when it may: attaching tells the rest.
    pub(crate) fn off(&self, item_type: &str) -> Option<String> {
        match &self.of {
            Origin::Decoder { item_type: Some(own) } if own != item_type => {
                Some(format!("It holds items of the type {own}; this input takes {item_type}."))
            }
            Origin::Device | Origin::Stored | Origin::Decoder { .. } => None,
        }
    }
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
    Sent(Result<String, Refusal>),
}

/// Why a command was not done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub(crate) place: Place,
    pub(crate) why: String,
}

/// What a refusal is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    /// The line `line` of a decoder.
    Line { decoder: String, line: String },
    /// The parameters of a decoder.
    Params { decoder: String },
    /// Nothing of it alone.
    Whole,
}

/// What the person asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Ask {
    /// This decoder on what it is to read.
    Attach {
        decoder: String,
        name: String,
        reads: Reads,
        params: Given,
    },
    /// This attachment to end.
    Detach(AttachmentId),
}

/// What a decoder is attached to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reads {
    /// Sources, one for each input.
    Inputs(Vec<SourceRefOwned>),
    /// Channels of digital lanes, by the names of the lines.
    Lines(Vec<(String, Pin)>),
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

/// Reads the decoders, the sources with the lanes among them, and the jobs of the session of `commands`.
pub(crate) async fn read(api: Caller, commands: Commands) -> Result<Done, Failed> {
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
    let lanes = if decoders.iter().any(|decoder| !decoder.lines.is_empty()) {
        lanes_of(&commands, sources.clone()).await?
    } else {
        Ok(Vec::new())
    };
    let mut attached = attachments(&made, &jobs);
    let sources = offered(&sources, &made, &decoders);
    for one in attached
        .iter_mut()
        .filter(|one| one.job.as_ref().is_some_and(|job| job.state == JobStateOwned::Running))
    {
        // one detached meanwhile has none
        one.rate = session.sources().decoder_rate(&cx, one.id).await.ok();
    }
    Ok(Done::Read(Shown { decoders, unready, sources, lanes, attached }))
}

/// The digital lanes among `sources`, or why they do not read: the decoders of items are shown all the same.
async fn lanes_of(commands: &Commands, sources: Vec<SourceInfoOwned>) -> Result<Result<Vec<Lane>, String>, Failed> {
    let captures = commands.captures();
    let read = move || lanes::read(&captures, &sources).map_err(|error| format!("The digital lanes do not read: {error}"));
    Ok(commands.blocking("decoders.lanes", read).await?)
}

/// Does what `ask` says; the answer in words.
pub(crate) async fn send(api: Caller, ask: Ask) -> Done {
    let sent = match ask {
        Ask::Attach { decoder, name, reads, params } => attach(&api, decoder, reads, params)
            .await
            .map(|attached| format!("{name} is attached as {}.", role(attached.attachment))),
        Ask::Detach(id) => {
            let detached = api.session().sources().detach_decoder(&api.cx(), id).await;
            detached.map(|()| format!("{} is detached.", role(id))).map_err(whole)
        }
    };
    Done::Sent(sent)
}

/// The refusal `why`, of nothing alone.
fn whole(why: impl ToString) -> Refusal {
    Refusal { place: Place::Whole, why: why.to_string() }
}

/// Attaches `decoder` to what it `reads`.
async fn attach(api: &Caller, decoder: String, reads: Reads, params: Given) -> Result<Attached, Refusal> {
    let cx = api.cx();
    let session = api.session();
    let sources = session.sources();
    let id = MaxLen::new(decoder.clone()).map_err(whole)?;
    let params = DecoderParamsOwned {
        type_hash: params.hash,
        bytes: MaxLen::new(params.bytes).map_err(|error| Refusal {
            place: Place::Params { decoder: decoder.clone() },
            why: error.to_string(),
        })?,
    };
    match reads {
        Reads::Inputs(inputs) => {
            let inputs = MaxLen::new(inputs).map_err(whole)?;
            let attached = sources.attach_decoder(&cx, id, inputs, params).await;
            attached.map_err(|error| refusal(error, decoder, &[]))
        }
        Reads::Lines(lines) => {
            let wires = lines.iter().map(wire).collect::<Result<Vec<_>, _>>()?;
            let wires = MaxLen::new(wires).map_err(whole)?;
            let attached = sources.attach_lines(&cx, id, wires, params).await;
            attached.map_err(|error| refusal(error, decoder, &lines))
        }
    }
}

fn wire((line, pin): &(String, Pin)) -> Result<LineWireOwned, Refusal> {
    Ok(LineWireOwned {
        line: MaxLen::new(line.clone()).map_err(whole)?,
        source: pin.source.clone(),
        channel: pin.channel,
    })
}

/// `error` as the refusal to attach `decoder` to the channels of `lines`, at the line or the parameters it is about.
fn refusal(error: CallError<SessionError>, decoder: String, lines: &[(String, Pin)]) -> Refusal {
    let why = error.to_string();
    let place = match &error {
        CallError::Api(SessionError::WrongParams) => Place::Params { decoder },
        _ => match refused_line(&why, lines) {
            Some(line) => Place::Line { decoder, line: line.to_owned() },
            None => Place::Whole,
        },
    };
    Refusal { place, why }
}

/// The `sources` that can be chosen, then what the decoders attached `made`, each with the type of its items as the library
/// tells it of `decoders`.
fn offered(sources: &[SourceInfoOwned], made: &[SourceInfoOwned], decoders: &[DecoderDetailOwned]) -> Vec<Offered> {
    let plain = sources.iter().map(|info| Offered {
        source: info.source.clone(),
        of: if info.live { Origin::Device } else { Origin::Stored },
    });
    let decoded = made.iter().map(|info| Offered {
        source: info.source.clone(),
        of: Origin::Decoder { item_type: item_type(info, decoders) },
    });
    plain.chain(decoded).collect()
}

/// The type of the items of `made`, an output that goes by the names of its decoder and its port.
fn item_type(made: &SourceInfoOwned, decoders: &[DecoderDetailOwned]) -> Option<String> {
    let (path, name) = (made.source.path.as_str(), made.name.as_str());
    let of = |decoder: &&DecoderDetailOwned| name == format!("{} {path}", decoder.info.name.as_str());
    let output = decoders.iter().find(of)?.outputs.iter().find(|output| output.name.as_str() == path)?;
    Some(output.item_type.as_str().to_owned())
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
    fn an_output_of_another_type_says_why_it_does_not_fit() {
        let offered = |item_type: Option<&str>| Offered {
            source: made("decoder-1", "bytes").source,
            of: Origin::Decoder { item_type: item_type.map(str::to_owned) },
        };
        assert_eq!(offered(Some("sw_items::I2cCall")).off("sw_items::I2cCall"), None);
        let why = offered(Some("sw_items::Text")).off("sw_items::I2cCall");
        assert_eq!(
            why.as_deref(),
            Some("It holds items of the type sw_items::Text; this input takes sw_items::I2cCall.")
        );
        assert_eq!(offered(None).off("sw_items::I2cCall"), None, "attaching tells it");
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
    fn a_refusal_of_the_parameters_stands_at_them() {
        let refused = refusal(CallError::Api(SessionError::WrongParams), "spi".to_owned(), &[]);
        assert_eq!(refused.place, Place::Params { decoder: "spi".to_owned() });
        let refused = refusal(CallError::Api(SessionError::UnknownDecoder), "spi".to_owned(), &[]);
        assert_eq!(refused.place, Place::Whole);
    }
}
