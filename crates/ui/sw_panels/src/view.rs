//! What a panel of a device adds to the shared parts: a [Model], a drawing of it and its requests. [ViewPanel] joins the
//! three into a [RolePanel].

use crate::{DevicePanel, PanelApi, Place, RolePanel};
use egui::Ui;
use sw_tree::live::Model;

/// A panel over one model of a device: plain data in, requests out.
///
/// The value itself holds what only the panel knows, such as a text being typed; it is not saved.
pub trait DeviceView: Default + Send + 'static {
    /// The state of the device it shows.
    type Model: Model;
    /// What the person can ask for.
    type Ask;

    /// Draws the model and gives back what was asked for. It sends nothing itself.
    fn draw(&mut self, ui: &mut Ui, device: &DevicePanel<Self::Model>) -> Vec<Self::Ask>;

    /// Sends `ask` to the device with [DevicePanel::send], which asks the person first where the call is dangerous.
    fn send(device: &mut DevicePanel<Self::Model>, ask: Self::Ask);

    /// What the panel says of itself beside its tab, name and value: "current" and "120 mA".
    fn stats(_model: &Self::Model) -> Vec<(String, String)> {
        Vec::new()
    }
}

/// The panel of a [DeviceView]: [role_panel!](crate::role_panel) makes one per tab.
pub struct ViewPanel<V: DeviceView> {
    device: DevicePanel<V::Model>,
    view: V,
}

impl<V: DeviceView> ViewPanel<V> {
    /// The panel of the device at `place`.
    pub fn new(api: PanelApi, place: Place) -> Self {
        Self { device: DevicePanel::new(api, place), view: V::default() }
    }
}

impl<V: DeviceView> RolePanel for ViewPanel<V> {
    fn ui(&mut self, ui: &mut Ui) {
        self.device.poll(ui.ctx());
        for ask in self.view.draw(ui, &self.device) {
            V::send(&mut self.device, ask);
        }
        self.device.question(ui);
    }

    fn stats(&self) -> Vec<(String, String)> {
        V::stats(self.device.model())
    }
}
