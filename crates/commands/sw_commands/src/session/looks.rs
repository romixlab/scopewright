//! `session.looks`: which script of the project shows the items of a track (SCR-12).

use super::{Reply, edit_in};
use crate::edits::Args;
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{LimitError, LookupError, TrackId};
use sw_looks::{Chosen, ShownBy};
use sw_script_api::{ScriptId, ScriptUse};
use sw_session_api::{LOOK_WHY_MAX, LOOKS_MAX, LookStateOwned, SessionError, TrackLookInfoOwned};
use sw_session_host::calls::cut;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The `looks` level of `session`, as [Commands](crate::Commands) serves it.
pub struct LooksLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> LooksLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

/// The tracks of `session` with a look, each with its script as it is now.
fn chosen(process: &Process, session: &Session) -> Vec<Chosen> {
    // read whole before the scripts are: the tapes and the scripts have a lock each
    let looks = session.tapes().looks();
    let of = |(track, script)| {
        let script = ScriptId(script);
        (track, script, process.scripts.script(session.id, script))
    };
    looks.into_iter().map(of).collect()
}

/// What shows each track of `session` that has a look.
fn shown_by(process: &Process, session: &Session) -> Vec<(TrackId, ShownBy)> {
    let language = process.scripts.language();
    process.looks.of(session.id, chosen(process, session), language.as_ref())
}

/// The decoders of the lanes of `session`: a track with a look is shown by it.
pub(crate) fn lane_decoders(process: &Process, session: &Session) -> sw_reader::Decoders {
    let mut decoders = process.item_decoders();
    for (track, by) in shown_by(process, session) {
        decoders.show_track(track, by);
    }
    decoders
}

fn refused<T>(error: SessionError) -> Reply<T> {
    Err(CallError::Api(error))
}

/// The start of `why` that fits.
fn short(why: &str) -> MaxLen<String, LOOK_WHY_MAX> {
    MaxLen::new(cut(why, LOOK_WHY_MAX).to_owned()).expect("cut to LOOK_WHY_MAX")
}

impl sw_session_api::looks::Looks for LooksLevel<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<TrackLookInfoOwned>, LOOKS_MAX>> {
        let session = self.process.session(cx)?;
        let language = self.process.scripts.language();
        let chosen = chosen(self.process, &session);
        let shown = self.process.looks.of(session.id, chosen.clone(), language.as_ref());
        let told = chosen.into_iter().zip(shown).map(|((track, script, text), (_, by))| {
            let may_run = text
                .as_ref()
                .is_some_and(|text| !text.info.waits && !text.info.is_old && text.info.used_as == ScriptUse::Look);
            let state = match by.fault() {
                None => LookStateOwned::Shows,
                Some(why) if may_run && language.is_some() => LookStateOwned::Failed { why: short(&why) },
                Some(why) => LookStateOwned::Waits { why: short(&why) },
            };
            TrackLookInfoOwned { track, script, name: text.map(|text| text.info.name), state }
        });
        Ok(MaxLen::new(told.take(LOOKS_MAX).collect()).expect("at most LOOKS_MAX"))
    }

    async fn choose(&self, cx: &CallContext, track: TrackId, script: ScriptId) -> Reply<()> {
        let session = self.process.session(cx)?;
        let Some(text) = self.process.scripts.script(session.id, script) else {
            return refused(SessionError::UnknownScript);
        };
        if text.info.used_as != ScriptUse::Look {
            return refused(SessionError::NotALook);
        }
        let (store, had) = {
            let tapes = session.tapes();
            (Arc::clone(tapes.captures().store()), tapes.looks())
        };
        match sw_chart_tracks::holds_items(&store, track) {
            None => return refused(SessionError::Lookup { lookup: LookupError::UnknownTrack }),
            Some(false) => return refused(SessionError::NoItems),
            Some(true) => {}
        }
        if had.get(&track) != Some(&script.0) {
            if had.len() >= LOOKS_MAX && !had.contains_key(&track) {
                let max = u32::try_from(LOOKS_MAX).expect("the limit fits u32");
                return refused(SessionError::Limit { limit: LimitError::TooMany { max } });
            }
            edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.choose_look(by, track, script.0))?;
        }
        self.process.looks.again(session.id, track);
        self.process.looks.moved();
        Ok(())
    }

    async fn clear(&self, cx: &CallContext, track: TrackId) -> Reply<()> {
        let session = self.process.session(cx)?;
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.clear_look(by, track))?;
        self.process.looks.moved();
        Ok(())
    }
}
