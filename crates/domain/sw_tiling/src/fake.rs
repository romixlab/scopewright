//! An app that arranges tiles without a window: it shows each desk as ordered, under the rules of the real one.

use crate::{HandsOn, Order, Tiler, TilesTold};
use std::sync::{Arc, Mutex};
use sw_layouts_api::TilesError;
use sw_session_host::lock::locked;
use wire_weaver::call::BoxFuture;

/// Tells the commands what the one window of the app shows.
type Tell = Box<dyn Fn(TilesTold) + Send + Sync>;

/// The fake app.
pub struct FakeTiler {
    tell: Tell,
    told: Mutex<TilesTold>,
    orders: Mutex<Vec<Order>>,
}

impl FakeTiler {
    /// An app that shows `told`, and gives `tell` each change; [Self::change] tells for the first time.
    pub fn new(told: TilesTold, tell: Tell) -> Arc<Self> {
        Arc::new(Self { tell, told: Mutex::new(told), orders: Mutex::default() })
    }

    /// Changes what it shows, as the person does or the app draws, and tells it.
    pub fn change(&self, change: impl FnOnce(&mut TilesTold)) {
        let told = {
            let mut told = locked(&self.told);
            change(&mut told);
            told.clone()
        };
        (self.tell)(told);
    }

    /// The person does `hands` with the tiles of every desk.
    pub fn hold(&self, hands: HandsOn) {
        self.change(|told| told.desks.iter_mut().for_each(|desk| desk.hands = hands));
    }

    /// What it was ordered to show so far.
    pub fn orders(&self) -> Vec<Order> {
        locked(&self.orders).clone()
    }
}

impl Tiler for FakeTiler {
    fn arrange(&self, order: Order) -> BoxFuture<'static, Result<(), TilesError>> {
        self.change(|told| {
            let desk = told.desks.iter_mut().find(|desk| desk.key == order.desk);
            desk.expect("a desk it told").tiles = order.tiles.clone();
        });
        locked(&self.orders).push(order);
        Box::pin(async { Ok(()) })
    }
}
