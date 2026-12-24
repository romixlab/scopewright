//! What becomes of a lasso the person drew (AI-34): its picture is taken, the agent of its project gets it, or the one
//! the person picks of several, and the keyboard goes to that agent's tile.

use eframe::egui;
use egui::emath::GuiRounding as _;
use egui::{Id, ViewportId};
use im_promise::{Failure, Promise};
use std::sync::Arc;
use sw_agent::TileId;
use sw_agent_ui::AgentWidget;
use sw_api::sw_api_types::SessionId;
use sw_api::sw_picture_api::{PictureError, PictureOwned};
use sw_commands::PICTURE_TASK;
use ve_app::prelude::Widget;
use ve_picture::{Outline, Place};

use super::App;
use super::placing::bring;
use crate::lasso::{self, Answer, Ground, Mark, Question};
use crate::pictures::{Shown, key};

/// The lasso between its release and the agent that gets it: one, as a new one takes its place.
pub(super) struct Lassoed {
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
    /// It is there.
    Here(Arc<PictureOwned>),
}

impl App {
    /// Follows the lasso, before the frame draws: takes up the one just drawn, gives it once its picture is there, and
    /// follows what the person answered.
    pub(super) fn follow_lasso(&mut self, ctx: &egui::Context) {
        if lasso::is_used(ctx) {
            self.tell_places(ctx);
        }
        if let Some(outline) = ve_picture::lasso_drawn(ctx) {
            lasso::ask(ctx, None);
            self.lassoed = Some(self.taken_up(ctx, outline));
        }
        let answer = lasso::take_answer(ctx);
        let Some(mut lassoed) = self.lassoed.take() else { return };
        let picture = match lassoed.photo() {
            Ok(Some(picture)) => picture,
            Ok(None) => {
                self.lassoed = Some(lassoed);
                return;
            }
            Err(why) => return lasso::refuse(ctx, lassoed.outline.window, why),
        };
        let agents = self.session.commands().agents_in(lassoed.session);
        if matches!(answer, Some(Answer::Cancel)) {
            return lasso::ask(ctx, None);
        }
        let given = self.taker(answer, &lassoed, &agents);
        let refused = match given.map(|tile| self.give(ctx, &lassoed, (tile, picture))) {
            Some(Ok(())) => return,
            Some(Err(why)) => Some(why),
            None => lassoed.asked.take().flatten(),
        };
        let question = Question {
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
        self.window_of(Some(session)).open_widget(Some(session), (tile, None));
    }

    /// The lasso `outline` in the project its window shows, its picture on the way.
    fn taken_up(&self, ctx: &egui::Context, outline: Outline) -> Lassoed {
        let windows = self.shown_windows();
        let window = windows.iter().find(|shown| shown.viewport == outline.window);
        let window = window.or_else(|| windows.iter().find(|shown| has_window(ctx, shown, outline.window)));
        let session = window.and_then(|shown| shown.session).unwrap_or_else(|| self.session.commands().focused());
        let ground = ground_of(ctx, &windows, (&outline, window));
        let commands = self.session.commands().clone();
        let pixels = self.pictures.lasso(ctx, outline.clone());
        let picture = Promise::spawn(&self.calls, "lasso", async move {
            // the app went away with the lasso
            let develop = pixels.await.unwrap_or(Err(PictureError::Late)).map_err(|why| why.to_string())?;
            let developed = commands.blocking(PICTURE_TASK, develop).await.map_err(|why| why.to_string())?;
            developed.map_err(|why| why.to_string())
        });
        Lassoed {
            outline,
            session,
            ground,
            picture: Photo::Coming(picture),
            asked: None,
        }
    }

    /// Gives `lassoed` with its `picture` to the agent in `tile` and brings that tile to the front.
    fn give(&mut self, ctx: &egui::Context, lassoed: &Lassoed, (tile, picture): (TileId, Arc<PictureOwned>)) -> Result<(), String> {
        let session = lassoed.session;
        let commands = self.session.commands().clone();
        let link = commands.give_lasso((session, tile), picture).map_err(|why| why.to_string())?;
        let is_its = |widget: &dyn Widget| sw_agent_ui::tile_of(widget) == Some(tile);
        // a tile that floats or has an OS window of its own is seen already
        let _is_in_a_tab = self.all_windows().into_iter().any(|window| bring(window, session, &is_its));
        if let Some(card) = commands.link_card(session, link) {
            let outline = lassoed.outline.clone();
            lasso::given(
                ctx,
                Mark {
                    session,
                    link,
                    target: card.link.target,
                    tile,
                    outline,
                    ground: lassoed.ground,
                },
            );
        }
        Ok(())
    }

    /// Tells the windows where the agents' tiles are and what each window shows; raises the one of the agent the
    /// keyboard goes to.
    fn tell_places(&self, ctx: &egui::Context) {
        let windows = self.shown_windows();
        let tiles = windows.iter().flat_map(|shown| shown.window.shell.open_widgets());
        let places = tiles.filter_map(|open| Some((sw_agent_ui::tile_of(open.widget)?, open.frame.place(ctx)?)));
        let places: Vec<(TileId, Place)> = places.collect();
        let tiles = tiles_shown(ctx, &windows).map(|(ground, _)| ground);
        let grounds = windows.iter().map(page_of).chain(tiles).collect();
        lasso::follow(ctx, places, grounds);
        let window = lasso::keys_window(ctx);
        let is_in_front = |window| ctx.input(|input| input.raw.viewports.get(&window).and_then(|info| info.focused));
        if let Some(window) = window.filter(|window| is_in_front(*window) == Some(false)) {
            ctx.send_viewport_cmd_to(window, egui::ViewportCommand::Focus);
        }
    }
}

impl Lassoed {
    /// Its picture, once it is there.
    ///
    /// # Errors
    ///
    /// Why there is none.
    fn photo(&mut self) -> Result<Option<Arc<PictureOwned>>, String> {
        let coming = match &mut self.picture {
            Photo::Here(picture) => return Ok(Some(picture.clone())),
            Photo::Coming(coming) => coming,
        };
        match coming.take() {
            None => Ok(None),
            Some(Ok(picture)) => {
                let picture = Arc::new(picture);
                self.picture = Photo::Here(picture.clone());
                Ok(Some(picture))
            }
            Some(Err(Failure::Failed { error, .. })) => Err(error),
            Some(Err(failed)) => Err(failed.to_string()),
        }
    }
}

/// Whether a tile of the window `shown` has the OS window `window`.
fn has_window(ctx: &egui::Context, shown: &Shown<'_>, window: ViewportId) -> bool {
    let mut places = shown.window.shell.open_widgets().filter_map(|open| open.frame.place(ctx));
    places.any(|place| place.window == window)
}

/// What `outline` was drawn on: the tile that has the most of it, else the page of `window`.
fn ground_of(ctx: &egui::Context, windows: &[Shown<'_>], (outline, window): (&Outline, Option<&Shown<'_>>)) -> Ground {
    let under = tiles_shown(ctx, windows).filter(|(_, place)| place.window == outline.window && outline.touches(place.rect));
    let shared = |place: &Place| place.rect.intersect(outline.bounds()).area();
    let under = under.max_by(|(_, a), (_, b)| shared(a).total_cmp(&shared(b))).map(|(ground, _)| ground);
    under.or_else(|| window.map(page_of)).unwrap_or(Id::NULL)
}

/// The tiles of `windows` on the screen, each where it is: one that moved is another ground, as the outline stays.
fn tiles_shown<'a>(ctx: &'a egui::Context, windows: &'a [Shown<'_>]) -> impl Iterator<Item = (Ground, Place)> + 'a {
    windows.iter().flat_map(move |shown| {
        shown.window.shell.open_widgets().filter_map(move |open| {
            let place = open.frame.place(ctx)?;
            let at = place.rect.round_ui();
            let at = [at.min.x, at.min.y, at.max.x, at.max.y].map(f32::to_bits);
            Some((Id::new((key(shown.viewport, &open), at)), place))
        })
    })
}

/// The page the window `shown` is on.
fn page_of(shown: &Shown<'_>) -> Ground {
    Id::new((shown.session, shown.window.page().key()))
}
