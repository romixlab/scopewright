//! What becomes of a lasso the person drew (AI-34): its picture is taken, the agent of its project gets it, or the one
//! the person picks of several, and the keyboard goes to that agent's tile.

use eframe::egui;
use egui::Id;
use im_promise::{Failure, Promise};
use std::sync::Arc;
use sw_across::WindowId;
use sw_agent::TileId;
use sw_agent_ui::AgentWidget;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_picture_api::{PictureError, PictureOwned};
use sw_commands::{AreaHold, Commands, PICTURE_TASK};
use ve_app::prelude::Widget;
use ve_picture::Outline;

use super::App;
use super::placing::{Hunt, Of};
use crate::areas::area_of;
use crate::lasso::{self, Answer, Mark, Question};
use crate::scene::{self, Ground};

/// The lasso between its release and the agent that gets it: one, as a new one takes its place.
pub(super) struct Lassoed {
    /// The window it was drawn in.
    window: WindowId,
    outline: Outline,
    session: SessionId,
    ground: Ground,
    picture: Photo,
    /// The person is asked who gets it, and why the last one picked did not.
    asked: Option<Option<String>>,
}

/// The picture of a lasso.
enum Photo {
    /// It is on its way.
    Coming(Promise<PictureOwned, String>),
    /// It is there, and the area is kept.
    Here(AreaHold),
}

impl App {
    /// Follows the lasso, before the frame draws: takes up the one just drawn, gives it once its picture is there, and
    /// follows what the person answered.
    pub(super) fn follow_lasso(&mut self, ctx: &egui::Context) {
        lasso::follow(ctx);
        if let Some(drawn) = lasso::take_drawn(ctx) {
            lasso::ask(ctx, None);
            self.lassoed = Some(self.taken_up(ctx, drawn));
        }
        let answer = lasso::take_answer(ctx);
        let Some(mut lassoed) = self.lassoed.take() else { return };
        let area = match lassoed.photo(self.session.commands()) {
            Ok(Some(area)) => area,
            Ok(None) => {
                self.lassoed = Some(lassoed);
                return;
            }
            Err(why) => return lasso::refuse(ctx, lassoed.window, why),
        };
        let agents = self.session.commands().agents_in(lassoed.session);
        if matches!(answer, Some(Answer::Cancel)) {
            return lasso::ask(ctx, None);
        }
        let given = self.taker(answer, &lassoed, &agents);
        let refused = match given.map(|tile| self.give(ctx, &lassoed, (tile, &area))) {
            Some(Ok(())) => return,
            Some(Err(why)) => Some(why),
            None => lassoed.asked.take().flatten(),
        };
        let question = Question {
            window: lassoed.window,
            outline: lassoed.outline.clone(),
            agents,
            refused: refused.clone(),
        };
        lasso::ask(ctx, Some(question));
        lassoed.asked = Some(refused);
        self.lassoed = Some(lassoed);
    }

    /// The one of `agents` that gets `lassoed` by the person's `answer`; `None` while the person is asked.
    fn taker(&mut self, answer: Option<Answer>, lassoed: &Lassoed, agents: &[(TileId, String)]) -> Option<TileId> {
        match (answer, agents) {
            (Some(Answer::Give(tile)), _) => Some(tile),
            (Some(Answer::Open), _) => {
                self.open_agents(lassoed.session);
                None
            }
            // asked once, the person answers: an agent that starts meanwhile does not take it by itself
            (None, [(tile, _)]) if lassoed.asked.is_none() => Some(*tile),
            (Some(Answer::Cancel) | None, _) => None,
        }
    }

    /// Opens a tile of agents in the project `session`: the person starts one there.
    fn open_agents(&mut self, session: SessionId) {
        let tile: Box<dyn Widget> = Box::<AgentWidget>::default();
        self.open_in(Some(session), (tile, None));
    }

    /// The lasso `outline` in the project its `window` shows, its picture on the way.
    fn taken_up(&self, ctx: &egui::Context, (window, outline): (WindowId, Outline)) -> Lassoed {
        let shown = scene::windows(ctx).into_iter().find(|shown| shown.id == window);
        let under = shown.as_ref().and_then(|shown| shown.under(&outline));
        // a window of tiles shows the project of its tile
        let session = shown
            .as_ref()
            .and_then(|shown| shown.session.or_else(|| shown.tiles.iter().find_map(|tile| tile.seen.project)));
        let session = session.unwrap_or_else(|| self.session.commands().focused());
        let ground = under.and_then(scene::Tile::ground).or(shown.as_ref().map(|shown| shown.page)).unwrap_or(Id::NULL);
        let commands = self.session.commands().clone();
        let pixels = self.pictures.lasso(ctx, (window, outline.clone()));
        let picture = Promise::spawn(&self.host.calls, "lasso", async move {
            // the app went away with the lasso
            let develop = pixels.await.unwrap_or(Err(PictureError::Late)).map_err(|why| why.to_string())?;
            let developed = commands.blocking(PICTURE_TASK, develop).await.map_err(|why| why.to_string())?;
            developed.map_err(|why| why.to_string())
        });
        Lassoed {
            window,
            outline,
            session,
            ground,
            picture: Photo::Coming(picture),
            asked: None,
        }
    }

    /// Gives `lassoed`, kept as `area`, to the agent in `tile` and brings that tile to the front.
    fn give(&mut self, ctx: &egui::Context, lassoed: &Lassoed, (tile, area): (TileId, &AreaHold)) -> Result<(), String> {
        let session = lassoed.session;
        let commands = self.session.commands().clone();
        let link = commands.give_area(area.id(), tile).map_err(|why| why.to_string())?;
        // a tile that floats or has an OS window of its own is seen already
        self.hunt(Hunt::new(session, Of::Agent(tile), self.places_from(session)));
        if let Some(card) = commands.link_card(session, link) {
            let outline = lassoed.outline.clone();
            lasso::given(
                ctx,
                Mark {
                    session,
                    link,
                    target: card.link.target,
                    tile,
                    window: lassoed.window,
                    outline,
                    ground: lassoed.ground,
                },
            );
        }
        Ok(())
    }
}

impl Lassoed {
    /// The area kept by `commands`, once its picture is there.
    ///
    /// # Errors
    ///
    /// Why there is none.
    fn photo(&mut self, commands: &Commands) -> Result<Option<AreaHold>, String> {
        let coming = match &mut self.picture {
            Photo::Here(area) => return Ok(Some(area.clone())),
            Photo::Coming(coming) => coming,
        };
        match coming.take() {
            None => Ok(None),
            Some(Ok(picture)) => {
                let area = area_of(&self.outline, Some(self.session), &picture.about);
                let area = commands.keep_area(area, Arc::new(picture));
                self.picture = Photo::Here(area.clone());
                Ok(Some(area))
            }
            Some(Err(Failure::Failed { error, .. })) => Err(error),
            Some(Err(failed)) => Err(failed.to_string()),
        }
    }
}
