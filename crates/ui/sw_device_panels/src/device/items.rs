//! A [DevicePanel] made from a text: the items it follows are known only once the text is read.

use super::DevicePanel;
use crate::{PanelApi, Place};
use std::sync::Arc;
use sw_tree::Items;
use sw_tree::typed::Device;

impl DevicePanel<Items> {
    /// The device at `place` whose items `wanted`, by full name, are followed. Other items or another device need
    /// another panel.
    pub fn of_items(panel_api: PanelApi, place: Place, wanted: Arc<[String]>) -> Self {
        Self { wanted, ..Self::new(panel_api, place) }
    }

    /// The device, whose API tells the types of its items; `None` while none is connected.
    pub fn device(&self) -> Option<&Device> {
        self.device.as_ref()
    }

    /// The items it follows.
    pub fn wanted(&self) -> &[String] {
        &self.wanted
    }

    /// Why the calls of the panel run without asking before a dangerous one; `None` when they ask.
    pub fn cannot_ask(&self) -> Option<&str> {
        self.questions.cannot_ask()
    }
}
