//! `layouts.tiles` as the app serves it.

use super::{approved, who};
use crate::{LayoutHost, tour};
use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_layouts_api::{TILE_NODES_MAX, TILE_STEPS_MAX, TileNodeOwned, TileStepOwned, TilesError};
use sw_session_host::lock::locked;
use sw_tiling::{ARRANGING, Order, TILES_WAIT_MAX, Tiler, UNDOING, Who, Wish};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What a command of the level answers.
type Reply<T> = Result<T, CallError<TilesError>>;

/// Why a session without an app has no tiles.
const NO_APP: &str = "this session shows no window";

/// The `tiles` level of the `layouts` area.
pub struct TilesLevel<'a, H> {
    process: &'a Arc<H>,
}

impl<'a, H: LayoutHost> TilesLevel<'a, H> {
    pub(crate) fn new(process: &'a Arc<H>) -> Self {
        Self { process }
    }

    fn tiler(&self) -> Result<Arc<dyn Tiler>, Error> {
        locked(self.process.tiling()).tiler.clone().ok_or_else(|| Error::unavailable(NO_APP))
    }

    /// The name to show for what `who` does by `wish`: that of an agent that arranges.
    fn notice(&self, who: &Who, wish: Wish<'_>) -> Option<String> {
        let is_told = who.is_agent() && matches!(wish, Wish::Steps(_));
        is_told.then(|| self.process.actors().name_of(who.actor)).flatten()
    }

    /// What became of `order`, given at `now`: the app has [TILES_WAIT_MAX] to draw it.
    async fn drawn(&self, tiler: &dyn Tiler, order: Order, now: SessionTime) -> Result<(), TilesError> {
        locked(self.process.tiling()).order(&order.desk, now + TILES_WAIT_MAX);
        let done = tiler.arrange(order);
        let expired = self.process.clock().sleep_until(now + TILES_WAIT_MAX);
        let late = async {
            expired.await;
            Err(TilesError::Late)
        };
        futures_lite::future::or(done, late).await
    }

    /// Does `wish` for the caller of `cx`, which came by the call at `path`.
    async fn arranged(&self, cx: &CallContext, path: &str, wish: Wish<'_>) -> Reply<()> {
        let is_approved = approved(&**self.process, cx, path);
        let tiler = self.tiler()?;
        let who = who(&**self.process, cx)?;
        let is_led = tour::may_arrange(&**self.process, cx, who.actor).await?;
        let plan = super::told(&**self.process).planned(&who, wish, is_approved).await.map_err(CallError::Api)?;
        if plan.after.is_like(&plan.before) {
            return Ok(());
        }
        let now = self.process.clock().now();
        let goes_on = locked(self.process.tiling()).running(&plan.desk, who.actor, now);
        let notice = self.notice(&who, wish).filter(|_| !is_led && !goes_on);
        let order = Order { desk: plan.desk.clone(), tiles: plan.after.clone(), notice };
        let done = self.drawn(tiler.as_ref(), order, now).await;
        let shown = self.process.clock().now();
        {
            let mut tiling = locked(self.process.tiling());
            tiling.order_done(&plan.desk);
            done.map_err(CallError::Api)?;
            if is_led {
                tiling.note_toured(&plan);
            }
            tiling.note(&who, &plan, (wish, goes_on, shown));
        }
        if !who.is_agent() {
            tour::hand_on(&**self.process, plan.desk.session);
        }
        Ok(())
    }
}

impl<H: LayoutHost> sw_layouts_api::Tiles for TilesLevel<'_, H> {
    async fn get(&self, cx: &CallContext) -> Reply<MaxLen<Vec<TileNodeOwned>, TILE_NODES_MAX>> {
        self.tiler()?;
        let who = who(&**self.process, cx)?;
        Ok(sw_tiling::list(&locked(self.process.tiling()), who))
    }

    async fn arrange(&self, cx: &CallContext, steps: MaxLen<Vec<TileStepOwned>, TILE_STEPS_MAX>) -> Reply<()> {
        self.arranged(cx, ARRANGING, Wish::Steps(&steps)).await
    }

    async fn undo(&self, cx: &CallContext) -> Reply<()> {
        self.arranged(cx, UNDOING, Wish::Undo).await
    }
}
