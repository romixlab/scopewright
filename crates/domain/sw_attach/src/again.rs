//! The decoders a project keeps, attached again when it opens or an undo brings them back (DEC-12).
//!
//! Opening decodes nothing: what a decoder made of the runs that are there is saved beside them, and taken over. Each then waits
//! for a new recording. One that this app cannot run, and a script that waits for its first Run, stands as attached but off,
//! with the reason as a failed job.
//!
//! A project may come from anyone. Nothing in it says that a script may run: the scripts' own rule decides, as for a script
//! attached by hand. What cannot stand at all, such as decoders that read each other in a circle, is left out with a word.

use crate::absent::absent;
use crate::attached::{ATTACHMENTS_MAX, Decoders, Entry, Made, Parts, change, name, role, shared_of};
use crate::chain::{self, ChainError};
use crate::decoding::{Following, Plan};
use crate::host::{SessionHost, Texts};
use crate::kept;
use crate::scripted::Script;
use std::collections::BTreeSet;
use std::sync::Arc;
use sw_api_types::{ActorId, SessionId};
use sw_decode::{DecoderKind, Halt, Port, Recipe, Why, Wire, ports_for};
use sw_items::attached_decoder::{AttachedDecoderOwned, KeptDecoderOwned};
use sw_session_api::{AttachmentId, ChangeKind};
use sw_session_host::lock::locked;

/// Where the decoders of a project are attached again.
pub struct Again<'a> {
    /// The session that has the project open.
    pub session: &'a Arc<dyn SessionHost>,
    /// Its id.
    pub id: SessionId,
    /// The scripts of the project.
    pub texts: &'a Arc<dyn Texts>,
    /// Whose jobs their decoding is.
    pub actor: ActorId,
    /// Makes the decoder of a file of the project with the lanes given, or says why there is none.
    pub make: &'a dyn Fn(&str, Vec<String>) -> Result<Made, String>,
    /// Whether the project opens: what they made is there. Else they decode every run.
    pub is_opening: bool,
}

/// The decoder of a kept attachment.
struct Found {
    kind: Arc<DecoderKind>,
    wires: Vec<Wire>,
    made: Option<Made>,
    /// Why it decodes nothing, for the place of one that does not run.
    off: Option<String>,
}

/// What a project keeps and what is attached, where the two differ.
#[derive(Default)]
pub struct Differs {
    /// Attached, and kept no longer.
    pub gone: Vec<AttachmentId>,
    /// Kept, and not attached.
    pub missing: Vec<AttachedDecoderOwned>,
    /// Made from a file, and kept with other lanes than those attached.
    pub changed: Vec<AttachedDecoderOwned>,
}

/// Attaches the decoders `kept` of a project again, each under its number; those left out, by number, and why. Reads the store:
/// not for a thread that serves calls.
pub fn attach_again(decoders: &Arc<Decoders>, again: &Again<'_>, kept: Vec<AttachedDecoderOwned>) -> Vec<(u32, String)> {
    let (ordered, circle) = in_order(kept);
    let mut left_out: Vec<_> = circle.iter().map(|one| (one.number, ChainError::Cycle.to_string())).collect();
    for one in ordered {
        let number = one.number;
        if let Err(why) = attach_one(decoders, again, one) {
            left_out.push((number, why));
        }
    }
    again.session.note(ChangeKind::Sources);
    again.session.note(ChangeKind::Jobs);
    left_out
}

/// `waiting` with each decoder behind those it reads from, and apart from them those that read each other in a circle or what
/// such a circle makes.
fn in_order(mut waiting: Vec<AttachedDecoderOwned>) -> (Vec<AttachedDecoderOwned>, Vec<AttachedDecoderOwned>) {
    let mut ordered = Vec::new();
    loop {
        let numbers: BTreeSet<u32> = waiting.iter().map(|one| one.number).collect();
        let waits = |one: &AttachedDecoderOwned| {
            let mut read = one.sources.iter().filter_map(|source| kept::number(&source.role));
            read.any(|number| numbers.contains(&number))
        };
        let (behind, ready): (Vec<_>, Vec<_>) = waiting.into_iter().partition(waits);
        if ready.is_empty() {
            return (ordered, behind);
        }
        ordered.extend(ready);
        waiting = behind;
    }
}

fn attach_one(decoders: &Arc<Decoders>, again: &Again<'_>, kept: AttachedDecoderOwned) -> Result<(), String> {
    let session = again.session;
    let id = AttachmentId(kept.number);
    if !decoders.has_room() {
        return Err(format!("the app has {ATTACHMENTS_MAX} decoders attached"));
    }
    let links = decoders.links(&**session);
    if links.iter().any(|link| link.role == role(id)) {
        return Err("another decoder has its number".to_owned());
    }
    let sources = kept::sources(&kept);
    let captures = session.tapes().captures().clone();
    let origin = chain::origin_again((&links, &captures), &role(id), &sources).map_err(|error| error.to_string())?;
    let script = script_of(again, &kept).map(Arc::new);
    let found = found((again, script.is_some()), &kept);
    let halt = Halt::default();
    if script.is_some() {
        // its task reads the text, and compiles one that may run
        halt.ask(Why::Changed);
    }
    let recipe = Recipe {
        kind: Arc::clone(&found.kind),
        params: params_of(&kept),
        host: Arc::clone(decoders.host_of(script.is_some() || found.made.is_some())),
        name: name(id, found.made.as_ref(), &sources),
        wires: found.wires,
    };
    let plan = Plan {
        id,
        recipe,
        sources,
        origin,
        actor: again.actor,
        shared: shared_of(session, (&found.kind, found.made.as_ref()), halt),
        script,
        made: found.made,
        kept,
        listed: Arc::downgrade(decoders),
    };
    let mut following = Following::new(session, plan);
    if let Some(why) = found.off {
        following.turn_off(why);
    }
    if again.is_opening {
        following.take_over(&**session);
    }
    let Parts { mut entry, ends } = Parts::of(session, following.plan());
    entry.is_kept = true;
    locked(&decoders.attached).push(entry);
    decoders
        .start(session, (following, None), ends)
        .map_err(|error| format!("it did not start: {error}"))
}

/// The script `kept` is written as, when it is one.
fn script_of(again: &Again<'_>, kept: &AttachedDecoderOwned) -> Option<Script> {
    let KeptDecoderOwned::Named { id, .. } = &kept.decoder else {
        return None;
    };
    Script::of(again.texts, again.id, id)
}

fn params_of(kept: &AttachedDecoderOwned) -> Vec<u8> {
    match &kept.decoder {
        KeptDecoderOwned::Named { params, .. } => params.to_vec(),
        KeptDecoderOwned::File { .. } | KeptDecoderOwned::Unknown(_) => Vec::new(),
    }
}

/// The decoder of `kept`; what stands in its place when this app cannot make it, and for a script, whose text is not read here.
fn found((again, is_script): (&Again<'_>, bool), kept: &AttachedDecoderOwned) -> Found {
    let why = if is_script {
        "the script is not read yet".to_owned()
    } else {
        match made_of(again, kept) {
            Ok(found) => return found,
            Err(why) => why,
        }
    };
    let kind = Arc::new(absent(kept));
    let made = match &kept.decoder {
        // attached again with its file, it takes this place
        KeptDecoderOwned::File { file, .. } => Some(Made {
            file: file.as_str().to_owned(),
            lanes: Vec::new(),
            kind: Arc::clone(&kind),
            digest: [0; 8],
        }),
        KeptDecoderOwned::Named { .. } | KeptDecoderOwned::Unknown(_) => None,
    };
    Found { kind, wires: Vec::new(), made, off: Some(why) }
}

/// The decoder of `kept`, one of the app or made from a file of the project, or why it cannot be made.
fn made_of(again: &Again<'_>, kept: &AttachedDecoderOwned) -> Result<Found, String> {
    let (kind, made) = match &kept.decoder {
        KeptDecoderOwned::Named { id, params_hash, .. } => {
            let kind = sw_decode::decoder(id).ok_or_else(|| format!("this app has no decoder {}", id.as_str()))?;
            if kind.params().hash != *params_hash {
                return Err("its settings are of another version of the decoder: attach it again".to_owned());
            }
            (kind, None)
        }
        KeptDecoderOwned::File { file, lanes } => {
            let made = (again.make)(file, lanes.iter().map(|lane| lane.as_str().to_owned()).collect());
            let made = made.map_err(|why| format!("{}: {why}", file.as_str()))?;
            (Arc::clone(&made.kind), Some(made))
        }
        KeptDecoderOwned::Unknown(_) => return Err("a later version of the app wrote it".to_owned()),
    };
    let wires = kept::wires(kept, &kind.about).map_err(|error| error.to_string())?;
    let ports = ports_for(&kind.about, kept.sources.len());
    let is_same = |(port, source): (&Port, &sw_items::attached_decoder::KeptSourceOwned)| {
        port.item.krate == source.item.krate.as_str() && port.item.path == source.item.path.as_str()
    };
    if ports.len() != kept.sources.len() || !ports.iter().zip(kept.sources.iter()).all(is_same) {
        return Err("it reads other items now: detach it, and attach it to a source of them".to_owned());
    }
    Ok(Found { kind, wires, made, off: None })
}

impl Decoders {
    /// Where the decoders attached in `session` differ from those its project keeps, `kept`, once an edit was taken back or done
    /// again.
    pub fn differ(&self, session: &Arc<dyn SessionHost>, kept: Vec<AttachedDecoderOwned>) -> Differs {
        let attached = locked(&self.attached);
        let own: Vec<&Entry> = attached.iter().filter(|entry| crate::attached::is_of(entry, session)).collect();
        let is_gone = |entry: &&&Entry| entry.is_kept && kept.iter().all(|one| one.number != entry.id.0);
        let mut differs = Differs {
            gone: own.iter().filter(is_gone).map(|entry| entry.id).collect(),
            ..Differs::default()
        };
        for one in kept {
            match own.iter().find(|entry| entry.id.0 == one.number) {
                None => differs.missing.push(one),
                Some(entry) if matches!(one.decoder, KeptDecoderOwned::File { .. }) && entry.kept.decoder != one.decoder => {
                    differs.changed.push(one);
                }
                Some(_) => {}
            }
        }
        differs
    }

    /// Has the decoder of `kept`, attached in `session`, decode as `made`, the same file with other lanes.
    pub fn change(&self, session: &Arc<dyn SessionHost>, kept: &AttachedDecoderOwned, made: &Made) {
        change(&mut locked(&self.attached), session, (made, &kept::sources(kept)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_items::attached_decoder::{KeptSourceOwned, KeptTypeOwned};
    use ww_api::prelude::MaxLen;

    fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
        MaxLen::new(text.to_owned()).expect("short")
    }

    /// The decoder `number` that reads an output of the decoder `reads`, or of a device.
    fn reading(number: u32, reads: Option<u32>) -> AttachedDecoderOwned {
        let role = reads.map_or("pw0".to_owned(), |reads| format!("decoder-{reads}"));
        let item = KeptTypeOwned { krate: text("sw_items"), path: text("I2cCall") };
        AttachedDecoderOwned {
            number,
            decoder: KeptDecoderOwned::File {
                file: text("files/a.dbc"),
                lanes: MaxLen::new(Vec::new()).expect("none"),
            },
            name: text("a"),
            sources: MaxLen::new(vec![KeptSourceOwned { role: text(&role), path: text("out"), item }]).expect("one"),
            lines: MaxLen::new(Vec::new()).expect("none"),
            outputs: MaxLen::new(Vec::new()).expect("none"),
        }
    }

    fn numbers(of: &[AttachedDecoderOwned]) -> Vec<u32> {
        of.iter().map(|one| one.number).collect()
    }

    #[test]
    fn a_decoder_comes_behind_the_one_it_reads_from() {
        let (ordered, circle) = in_order(vec![reading(1, Some(2)), reading(2, Some(3)), reading(3, None), reading(4, Some(9))]);
        assert_eq!((numbers(&ordered), numbers(&circle)), (vec![3, 4, 2, 1], Vec::new()));
    }

    #[test]
    fn a_circle_and_what_reads_it_are_apart() {
        let (ordered, circle) = in_order(vec![
            reading(1, Some(2)),
            reading(2, Some(1)),
            reading(3, Some(2)),
            reading(4, Some(4)),
            reading(5, None),
        ]);
        assert_eq!((numbers(&ordered), numbers(&circle)), (vec![5], vec![1, 2, 3, 4]));
    }
}
