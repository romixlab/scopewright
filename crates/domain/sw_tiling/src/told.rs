//! Waiting for what the windows tell: a tile that appears or goes, a person who lets go.

use crate::{Plan, Tiling, Who, Wish};
use std::sync::Mutex;
use sw_api_types::{SessionSpan, TileNumber, WidgetRefOwned};
use sw_layouts_api::TilesError;
use sw_session_host::Clock;
use sw_session_host::lock::locked;

/// Longest an arrangement waits for the person to let go of a tile or to stop typing in one.
pub const HANDS_WAIT_MAX: SessionSpan = SessionSpan::new(2_000_000_000);

/// Longest a command waits until the app shows, moved or closed a tile.
pub const TILES_WAIT_MAX: SessionSpan = SessionSpan::new(3_000_000_000);

/// The tiles as the windows tell them, for a call that waits for a change.
pub struct Told<'a> {
    /// The tiles.
    pub tiling: &'a Mutex<Tiling>,
    /// The session's clock.
    pub clock: &'a dyn Clock,
}

impl Told<'_> {
    /// What `look` finds in what the windows tell, looked for again at each change for at most `wait`.
    async fn found<T>(&self, wait: SessionSpan, mut look: impl FnMut(&Tiling) -> Option<T>) -> Option<T> {
        let mut expired = self.clock.sleep_until(self.clock.now() + wait);
        loop {
            let news = {
                let mut tiling = locked(self.tiling);
                if let Some(found) = look(&tiling) {
                    return Some(found);
                }
                tiling.news()
            };
            let told = async {
                // the sender goes with the session: then the time ends it
                if news.await.is_err() {
                    std::future::pending::<()>().await;
                }
                false
            };
            let is_over = futures_lite::future::or(told, async {
                (&mut expired).await;
                true
            });
            if is_over.await {
                return None;
            }
        }
    }

    /// The tile that shows `widget`, once the app drew it; `None` without an app.
    pub async fn tile_of(&self, widget: &WidgetRefOwned) -> Option<TileNumber> {
        locked(self.tiling).tiler.as_ref()?;
        self.found(TILES_WAIT_MAX, |tiling| {
            let mut tiles = tiling.tiles();
            tiles.find(|here| here.widget.as_ref() == Some(widget)).map(|here| here.seen.tile)
        })
        .await
    }

    /// Waits until no tile shows `widget`, which was closed.
    pub async fn gone(&self, widget: &WidgetRefOwned) {
        let is_gone = |tiling: &Tiling| tiling.tiles().all(|here| here.widget.as_ref() != Some(widget)).then_some(());
        // a tile whose program the person is asked about stays until they answer
        let _is_gone = self.found(TILES_WAIT_MAX, is_gone).await;
    }

    /// The plan of `wish`, once the person lets go of the tiles it moves.
    ///
    /// # Errors
    ///
    /// Why it cannot be done, or that the person has the tiles in hand still.
    pub async fn planned(&self, who: &Who, wish: Wish<'_>, is_approved: bool) -> Result<Plan, TilesError> {
        let mut why = TilesError::Late;
        let look = |tiling: &Tiling| {
            let plan = match Plan::of(tiling, who, wish) {
                Ok(plan) => plan,
                Err(error) => return Some(Err(error)),
            };
            if let Some(waits) = plan.waits(tiling).filter(|_| who.is_agent()) {
                why = waits;
                return None;
            }
            let is_refused = !is_approved && plan.asks(tiling, who);
            Some(if is_refused { Err(TilesError::Private) } else { Ok(plan) })
        };
        let planned = self.found(HANDS_WAIT_MAX, look).await;
        planned.unwrap_or(Err(why))
    }
}
