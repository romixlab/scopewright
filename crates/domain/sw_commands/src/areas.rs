//! `areas`: what the person drew around in a window (PLAT-79, AI-34), kept, looked at, given to agents and let go.
//!
//! The app keeps an area with [Commands::keep_area] once its picture is there. An agent sees the areas given to it;
//! `areas.give` is a person's call, which the gate holds to whatever the policy says.

use crate::commands::Commands;
use crate::process::Process;
use std::sync::Arc;
use sw_agent::{TellError, TileId};
use sw_api_types::{AreaId, AreaOwned, PictureAboutOwned, SessionId, TargetOwned, TileNumber, cut_list};
use sw_areas::{AreaHold, AreaNoRoom, AreaPictures, Seen};
use sw_areas_api::{AREAS_MAX, AreaInfoOwned, AreasError};
use sw_links::{HandOver, HandOverError, names, span_text};
use sw_pictures::PictureArea;
use sw_session_host::lock::locked;
use sw_tiling::{Terminal, Viewer};
use sw_view_api::{LinkId, ViewError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What a command on an area answers.
type Reply<T> = Result<T, CallError<AreasError>>;

/// An area called `name` in a few words: "area on Timeline: I2C1, VBUS, 12.4 to 13.1 ms". What stands on other widgets
/// is left to the link: it is data, and the line is the person's own.
fn words(name: &str, about: &PictureAboutOwned) -> String {
    let Some(timeline) = about.timelines.first() else {
        return name.to_owned();
    };
    let lanes: Vec<&str> = timeline.tracks.iter().map(|track| track.name.as_str()).collect();
    let more = usize::try_from(timeline.tracks_left_out.get()).unwrap_or(usize::MAX);
    let lanes = names(&lanes, lanes.len().saturating_add(more));
    let parts = [Some(lanes), timeline.range.map(span_text)];
    let parts = parts.into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
    if parts.is_empty() {
        name.to_owned()
    } else {
        format!("{name}: {parts}")
    }
}

impl Commands {
    /// Keeps `area` with its `pictures` as long as the answer or a copy of it lives, or an agent has a link to it. The
    /// area gets a number of its own, whatever it had. The oldest areas that agents alone have go for it when room is short.
    ///
    /// # Errors
    ///
    /// [AreaNoRoom] when what the app holds itself takes all the room.
    pub fn keep_area(&self, area: AreaOwned, pictures: impl Into<AreaPictures>) -> Result<AreaHold, AreaNoRoom> {
        AreaHold::new(&self.process.areas, area, pictures.into())
    }

    /// A hold on area `id`; `None` when it is no longer kept.
    pub fn hold_area(&self, id: AreaId) -> Option<AreaHold> {
        AreaHold::on(&self.process.areas, id)
    }

    /// Gives area `id` to the agent in `tile`: a line with its link goes on the agent's prompt, with what it was drawn
    /// on, the lanes and the span under it. The person presses Enter. It is given to the program that runs there now: one
    /// started in the tile later sees nothing of it.
    ///
    /// # Errors
    ///
    /// [HandOverError] as [Commands::hand_over], and for an area that is not kept or of no project.
    pub fn give_area(&self, id: AreaId, tile: TileId) -> Result<LinkId, HandOverError> {
        let kept = locked(&self.process.areas).kept(id).ok_or(HandOverError::Link(sw_links::UNKNOWN))?;
        let session = kept.area.project.ok_or(HandOverError::NoProject)?;
        // the line says no more than the agent sees
        let viewer = Viewer::Agent { own: Some(tile) };
        let given = locked(&self.process.areas).as_given(id, &viewer).ok_or(HandOverError::Link(sw_links::UNKNOWN))?;
        let name = format!("area on {}", given.area.about.title.as_str());
        let what = words(&name, &given.area.about);
        let target = TargetOwned::Area { area: id, at: None };
        // taken before the line goes out: a program that takes the place meanwhile gets no more than the line
        let run = self.agents().run(tile).ok_or(HandOverError::Tell(TellError::Ended))?;
        let link = self.hand_to(session, tile, HandOver { target, name, what })?;
        locked(&self.process.areas).given(id, (tile, run), link);
        Ok(link)
    }

    /// Takes the area link `link` of `session` leads to back from every agent. Once nothing else holds it, its picture
    /// and what lay under it are forgotten and the link leads nowhere.
    pub fn drop_area(&self, session: SessionId, link: LinkId) {
        if let Some(TargetOwned::Area { area, .. }) = sw_links::target_of(&*self.process, session, link) {
            locked(&self.process.areas).take_back(area, None);
        }
    }

    /// Whether the area link `link` of `session` leads to is still kept.
    pub fn keeps_area(&self, session: SessionId, link: LinkId) -> bool {
        let target = sw_links::target_of(&*self.process, session, link);
        matches!(target, Some(TargetOwned::Area { area, .. }) if locked(&self.process.areas).has(session, area))
    }
}

/// The `areas` area, as [Commands] serves it.
pub struct AreasArea<'a> {
    commands: &'a Commands,
}

impl<'a> AreasArea<'a> {
    pub(crate) fn new(commands: &'a Commands) -> Self {
        Self { commands }
    }

    fn process(&self) -> &'a Arc<Process> {
        &self.commands.process
    }

    /// The program in the tile numbered `tile`; `None` for a tile without one.
    async fn program(&self, tile: TileNumber) -> Result<Option<TileId>, Error> {
        let seen = PictureArea::new(self.process()).tiles_seen().await?;
        let terminal = seen.into_iter().find(|seen| seen.tile == tile).and_then(|seen| seen.terminal);
        Ok(match terminal {
            Some(Terminal::Of(program)) => Some(program),
            Some(Terminal::Unused) | None => None,
        })
    }
}

/// Why an area was not given, as the command answers it.
fn refusal(why: &HandOverError) -> AreasError {
    match why {
        HandOverError::Link(ViewError::Lookup { lookup }) => AreasError::Lookup { lookup: *lookup },
        HandOverError::Link(ViewError::Limit { limit }) => AreasError::Limit { limit: *limit },
        HandOverError::Link(_) => AreasError::UnknownArea,
        HandOverError::Tell(_) | HandOverError::Shell => AreasError::NoAgent,
        HandOverError::NoProject => AreasError::NoProject,
    }
}

impl sw_areas_api::Areas for AreasArea<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<AreaInfoOwned>, AREAS_MAX>> {
        let viewer = PictureArea::new(self.process()).viewer(cx)?;
        Ok(cut_list(locked(&self.process().areas).list(&viewer)))
    }

    async fn look(&self, cx: &CallContext, area: AreaId) -> Reply<AreaOwned> {
        let viewer = PictureArea::new(self.process()).viewer(cx)?;
        let cameras = sw_pictures::cameras(&**self.process(), cx)?;
        match locked(&self.process().areas).seen(area, &viewer) {
            Seen::Open(kept) => Ok(kept.area_for(cameras)),
            Seen::Refused | Seen::Gone => Err(CallError::Api(AreasError::UnknownArea)),
        }
    }

    async fn give(&self, _cx: &CallContext, area: AreaId, tile: TileNumber) -> Reply<LinkId> {
        if locked(&self.process().areas).kept(area).is_none() {
            return Err(CallError::Api(AreasError::UnknownArea));
        }
        let agent = self.program(tile).await?.ok_or(CallError::Api(AreasError::NoAgent))?;
        self.commands.give_area(area, agent).map_err(|why| CallError::Api(refusal(&why)))
    }

    async fn drop(&self, cx: &CallContext, area: AreaId) -> Reply<()> {
        let viewer = PictureArea::new(self.process()).viewer(cx)?;
        let mut areas = locked(&self.process().areas);
        if !matches!(areas.seen(area, &viewer), Seen::Open(_)) {
            return Err(CallError::Api(AreasError::UnknownArea));
        }
        areas.take_back(area, viewer.own());
        Ok(())
    }
}
