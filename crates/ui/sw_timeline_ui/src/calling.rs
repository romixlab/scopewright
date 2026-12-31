//! An entry in a lane's menu or the selection's that calls its module (DATA-26): the window makes the call.

use eventfull_timeline::widget::LaneActionChosen;
use sw_api::sw_data_api::NewModuleCallOwned;
use sw_capture::TickSpan;
use sw_commands::Commands;
use sw_linked_ui::exporting::range;

/// Hands the entry `chosen` in a lane's menu to the window where it calls its module; whether it does.
pub(crate) fn chosen_on_lane(ctx: &egui::Context, commands: &Commands, chosen: &LaneActionChosen) -> bool {
    tell(ctx, commands, sw_module_menus::lane_call(commands, (&chosen.id, chosen.track.track)))
}

/// The same of the entry `id` chosen over the span `selected`.
pub(crate) fn chosen_over_span(ctx: &egui::Context, commands: &Commands, (id, selected): (&str, TickSpan)) -> bool {
    tell(ctx, commands, sw_module_menus::span_call(commands, (id, range(selected))))
}

fn tell(ctx: &egui::Context, commands: &Commands, call: Option<Result<NewModuleCallOwned, String>>) -> bool {
    match call {
        Some(Ok(new)) => {
            sw_module_menus::ask_call(ctx, new);
            sw_module_menus::tell_call(ctx, || Some(commands.focused()));
        }
        Some(Err(why)) => sw_panels::notice::raise(ctx, "The module was not called", why),
        None => return false,
    }
    true
}
