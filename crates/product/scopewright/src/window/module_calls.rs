//! The calls of modules that the person chose in a menu of the window (DATA-26).

use super::Window;
use eframe::egui;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{ModuleClickedOwned, NewModuleCallOwned, StepRefOwned};
use ve_dash::Message;

impl Window {
    /// Follows the calls that run, and keeps what came of each in the messages of the bottom bar: a toast goes away.
    pub(super) fn poll_module_calls(&mut self, ctx: &egui::Context) {
        for said in self.module_calls.poll(ctx, self.shell.jobs()) {
            self.shell.messages().push(Message::new(said.tone, said.text));
        }
    }

    /// Makes the calls chosen in the menus of the timeline and of the devices of the project in front.
    pub(super) fn follow_module_calls(&mut self, ctx: &egui::Context) {
        let front = self.commands.focused();
        for new in sw_module_menus::take_calls(ctx, |id| id == front) {
            self.module_calls.begin(ctx, new);
        }
    }

    /// Calls the module of `entry` about nothing: it stands in the menu of modules.
    pub(super) fn call_module(&mut self, ctx: &egui::Context, entry: StepRefOwned) {
        self.module_calls.begin(ctx, NewModuleCallOwned { entry, on: ModuleClickedOwned::Nothing });
    }

    /// Calls the module of `entry` about the table of the project at `path`.
    pub(super) fn call_about_table(&mut self, ctx: &egui::Context, path: DataPathOwned, entry: StepRefOwned) {
        let on = ModuleClickedOwned::Table { at: DataRefOwned { place: DataPlaceOwned::Project, path } };
        self.module_calls.begin(ctx, NewModuleCallOwned { entry, on });
    }
}
