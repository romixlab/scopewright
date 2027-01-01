//! `session.orientations`: how the numbers of a track say an orientation, and the model that turns by them (TL-384, TL-385),
//! and what the data says they mean (TL-386).

use super::{Reply, edit_in, looks};
use crate::edits::Args;
use crate::process::Process;
use crate::project;
use std::sync::Arc;
use sw_api_types::eventfull_core::PathEditOwned;
use sw_api_types::{DataPathOwned, LookupError, TrackId};
use sw_capture::eventfull_store::LaneTrack;
use sw_data::track_settings::{model_key, model_of, model_path, model_value};
use sw_data_api::{Data as _, DataError, SETTING_KEY_MAX, SETTING_VALUE_MAX};
use sw_data_commands::DataArea;
use sw_mesh::Format;
use sw_session::ItemError;
use sw_session_api::{
    ChangeKind, MountingFound, MountingMotions, ORIENTATION_FITS_MAX, ORIENTATION_WORDS_MAX, OrientationDoubt, OrientationFitOwned,
    OrientationOwned, OrientationSearch, OrientationsFoundOwned, SessionError, TrackOrientationInfoOwned,
};
use sw_session_host::calls::{cut, invalid, wrong_state};
use sw_session_host::host::blocking;
use sw_track_reads::told_by;
use sw_turns::{Convention, Doubt, Fit, Found, NoConvention, NoMounting, NoSearch, Search};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// What an agent is told of a track whose numbers say nothing: a lane's menu is the person's.
const NOT_SAID: &str = "its numbers say no orientation: session.orientations.set says what they mean";
/// The name of the work that reads many items of a track.
const TASK: &str = "sw-orientations";
/// The argument that holds the orientation, the file of the model, the search or the motions.
const SECOND: u8 = 1;

/// The `orientations` level of `session`, as [Commands](crate::Commands) serves it.
pub struct OrientationsLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> OrientationsLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// Makes `edit` in the project of the caller of `cx` by one entry of theirs, which one undo takes back.
    fn edit(&self, cx: &CallContext, edit: PathEditOwned) -> Reply<()> {
        let session = self.process.session(cx)?;
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.edit_paths(by, vec![edit]).map_err(ItemError::Store))?;
        session.note(ChangeKind::Data);
        Ok(())
    }

    /// Refuses a track that the session of the caller of `cx` does not have.
    fn check_track(&self, cx: &CallContext, track: TrackId) -> Reply<()> {
        let session = self.process.session(cx)?;
        let captures = session.tapes().captures().clone();
        let tracks = captures.lanes().map_err(|why| project::io("read", &why))?;
        tracks
            .get(LaneTrack::of(track))
            .map(|_| ())
            .ok_or_else(|| refusal(lookup(LookupError::UnknownTrack)))
    }
}

const fn lookup(lookup: LookupError) -> SessionError {
    SessionError::Lookup { lookup }
}

fn refusal(error: SessionError) -> CallError<SessionError> {
    CallError::Api(error)
}

/// The answer to an orientation that cannot be kept for `why`.
fn answer(why: NoConvention) -> CallError<SessionError> {
    match why {
        NoConvention::NoTrack => refusal(lookup(LookupError::UnknownTrack)),
        NoConvention::NotSaid => wrong_state(NOT_SAID),
        NoConvention::Unusable(why) => invalid(SECOND, &why),
        NoConvention::Store(why) => project::io("read", &why),
    }
}

/// The start of `text` that an answer holds.
fn short(text: &str) -> MaxLen<String, ORIENTATION_WORDS_MAX> {
    MaxLen::new(cut(text, ORIENTATION_WORDS_MAX).to_owned()).expect("cut to ORIENTATION_WORDS_MAX")
}

/// Why the numbers of a track mean no orientation, in words for an agent.
fn reason(why: &NoConvention) -> String {
    match why {
        NoConvention::NotSaid => NOT_SAID.to_owned(),
        other => other.to_string(),
    }
}

/// The convention `found` of a track whose model is the file `model`, as `get` answers it.
fn info(found: &Result<Convention, NoConvention>, model: Option<DataPathOwned>) -> TrackOrientationInfoOwned {
    let told = found.as_ref().map_err(reason).and_then(|found| {
        let told = sw_turns::told(found.orientation()).map_err(|why| why.to_string())?;
        Ok((found, told))
    });
    match told {
        Ok((found, orientation)) => TrackOrientationInfoOwned {
            orientation: Some(orientation),
            words: short(&found.words()),
            is_kept: found.is_kept(),
            others: found.others(),
            why: None,
            model,
        },
        Err(why) => TrackOrientationInfoOwned {
            orientation: None,
            words: MaxLen::default(),
            is_kept: false,
            others: ww_si::Count::new(0),
            why: Some(short(&why)),
            model,
        },
    }
}

/// The answer to a search that had nothing to look at, for `why`.
fn no_search(why: NoSearch) -> CallError<SessionError> {
    match why {
        NoSearch::Convention(why @ (NoConvention::NoTrack | NoConvention::Store(_))) => answer(why),
        NoSearch::Unread(why) => told_by(why, lookup),
        NoSearch::Sensor(_) => invalid(SECOND, &why.to_string()),
        NoSearch::Convention(_) | NoSearch::Numbers(_) => wrong_state(&why.to_string()),
    }
}

/// The answer to three motions that say no mounting, for `why`.
fn no_mounting(why: NoMounting) -> CallError<SessionError> {
    match why {
        NoMounting::Unread(why) => told_by(why, lookup),
        NoMounting::NoTurn(..) | NoMounting::Motions(_) => invalid(SECOND, &why.to_string()),
    }
}

/// What a search `found`, as `find` answers it.
fn found(found: &Found) -> Result<OrientationsFoundOwned, NoConvention> {
    let Found { ranking, accelerometer, gyroscope } = found;
    let fits: Vec<_> = ranking.fits.iter().take(ORIENTATION_FITS_MAX).map(fit).collect::<Result<_, _>>()?;
    let left_out = ranking.fits.len().saturating_sub(fits.len());
    Ok(OrientationsFoundOwned {
        fits: MaxLen::new(fits).expect("at most ORIENTATION_FITS_MAX were taken"),
        left_out: ww_si::Count::new(u32::try_from(left_out).unwrap_or(u32::MAX)),
        doubt: ranking.doubt.as_ref().map(doubt),
        words: short(&ranking.doubt.as_ref().map(Doubt::words).unwrap_or_default()),
        accelerometer: *accelerometer,
        gyroscope: *gyroscope,
        at_rest: ranking.at_rest,
        turning: ranking.turning,
        tilt: ranking.tilt,
    })
}

fn fit(fit: &Fit) -> Result<OrientationFitOwned, NoConvention> {
    Ok(OrientationFitOwned {
        orientation: sw_turns::told(&fit.of)?,
        words: short(&fit.words),
        error: fit.error(),
        up_error: fit.up_error,
        turn_error: fit.turn_error,
    })
}

const fn doubt(doubt: &Doubt) -> OrientationDoubt {
    match doubt {
        Doubt::NoAccelerometer => OrientationDoubt::NoAccelerometer,
        Doubt::TooFew(_) => OrientationDoubt::TooFew,
        Doubt::NeverTilted(_) => OrientationDoubt::NeverTilted,
        Doubt::NoneFits(_) => OrientationDoubt::NoneFits,
        Doubt::Alike(_) => OrientationDoubt::Alike,
    }
}

impl sw_session_api::orientations::Orientations for OrientationsLevel<'_> {
    async fn get(&self, cx: &CallContext, track: TrackId) -> Reply<TrackOrientationInfoOwned> {
        let session = self.process.session(cx)?;
        let decoders = looks::lane_decoders(self.process, &session);
        let captures = session.tapes().captures().clone();
        let found = match Convention::of(&captures, &decoders, track) {
            Err(why @ (NoConvention::NoTrack | NoConvention::Store(_))) => return Err(answer(why)),
            found => found,
        };
        let model = model_of(captures.store(), track).and_then(|path| MaxLen::new(path).ok());
        Ok(info(&found, model.map(DataPathOwned)))
    }

    async fn set(&self, cx: &CallContext, track: TrackId, orientation: OrientationOwned) -> Reply<()> {
        let session = self.process.session(cx)?;
        let decoders = looks::lane_decoders(self.process, &session);
        let captures = session.tapes().captures().clone();
        let of = sw_turns::kept(&orientation).map_err(answer)?;
        let edit = sw_turns::putting(&captures, &decoders, (track, of)).map_err(answer)?;
        self.edit(cx, edit)
    }

    async fn clear(&self, cx: &CallContext, track: TrackId) -> Reply<()> {
        let session = self.process.session(cx)?;
        let store = Arc::clone(session.tapes().captures().store());
        let edit = sw_turns::clearing(&store, track).map_err(answer)?;
        self.edit(cx, edit.ok_or_else(|| refusal(lookup(LookupError::UnknownEntry)))?)
    }

    async fn set_model(&self, cx: &CallContext, track: TrackId, file: Option<DataPathOwned>) -> Reply<()> {
        self.check_track(cx, track)?;
        let value = file.map(|file| self.model_file(cx, file.0.as_str())).transpose()?;
        let key = MaxLen::<_, SETTING_KEY_MAX>::new(model_key(track)).expect("the key of a model is short");
        let made = DataArea::new(self.process).set_setting(cx, key, value).await;
        made.map_err(|error| match error.into_api() {
            Ok(DataError::Conflict) => refusal(SessionError::Conflict),
            Ok(other) => wrong_state(&other.to_string()),
            Err(common) => common.into(),
        })
    }

    async fn find(&self, cx: &CallContext, track: TrackId, wanted: OrientationSearch) -> Reply<OrientationsFoundOwned> {
        let session = self.process.session(cx)?;
        let tasks = Arc::clone(&session.tasks);
        let process = Arc::clone(self.process);
        let OrientationSearch { range, accelerometer, gyroscope } = wanted;
        let work = move || {
            let decoders = looks::lane_decoders(&process, &session);
            let captures = session.tapes().captures().clone();
            let search = Search { track, range, accelerometer, gyroscope };
            sw_turns::find(&*session, (&captures, &decoders), &search)
        };
        let answered = blocking(&*tasks, TASK, work).await?.map_err(no_search)?;
        found(&answered).map_err(answer)
    }

    async fn find_mounting(&self, cx: &CallContext, track: TrackId, motions: MountingMotions) -> Reply<MountingFound> {
        let session = self.process.session(cx)?;
        let tasks = Arc::clone(&session.tasks);
        let decoders = looks::lane_decoders(self.process, &session);
        let captures = session.tapes().captures().clone();
        let convention = Convention::of(&captures, &decoders, track).map_err(answer)?;
        let MountingMotions { level, forward, left } = motions;
        let work = move || convention.mounting(&*session, [level, forward, left]);
        let mounted = blocking(&*tasks, TASK, work).await?.map_err(no_mounting)?;
        Ok(MountingFound {
            measured: mounted.measured,
            right_angled: mounted.right_angled,
            apart: mounted.apart,
            astray: mounted.astray,
        })
    }
}

impl OrientationsLevel<'_> {
    /// The value of the setting that makes the file at `path` of the project of the caller of `cx` a model; refused for a file that
    /// is not there and for one that is no mesh.
    fn model_file(&self, cx: &CallContext, path: &str) -> Reply<MaxLen<String, SETTING_VALUE_MAX>> {
        let value = model_value(path);
        if model_path(&value).is_none() {
            return Err(invalid(SECOND, "a model is a file of the project: files/models/case.stl"));
        }
        if Format::of_name(path).is_none() {
            return Err(invalid(SECOND, "a model is a mesh: STL, glTF, OBJ, 3MF or COLLADA"));
        }
        let session = self.process.session(cx)?;
        let is_there = session.tapes().captures().store().path_value(path).is_some();
        if !is_there {
            return Err(refusal(SessionError::NotFound));
        }
        MaxLen::new(value).map_err(|_long| invalid(SECOND, "the path of the file is too long"))
    }
}
