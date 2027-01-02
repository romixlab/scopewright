//! Which commands a script tried on the demo may call (SCR-1): the ones listed here, which stay in the demo.
//!
//! A command that is not listed is refused, so a new one is too, until somebody has read what it does and listed it.

use ww_self::ApiBundleOwned;

/// Where the devices' own commands lie. The demo has the pretend dongle alone, so all of them stay.
const DEVICES: &str = "devices";

/// The commands that stay in the demo, by name: they reach its sessions in RAM, its actors and its pretend dongle.
///
/// Left out is every command that reads, writes or lists files of this PC, opens a program, goes to the network, or
/// asks a port of the app: its device hub, its inputs, its window. That a demo has no folder and no port today is no
/// reason to list one.
pub const STAYS: &[&str] = &[
    "actors.acts",
    "actors.answer",
    "actors.approvals",
    "actors.grant",
    "actors.grants",
    "actors.list",
    "actors.me",
    "actors.policy",
    "actors.resume",
    "actors.revoke",
    "actors.stop",
    "capture.append",
    "capture.append_frames",
    "capture.append_levels",
    "capture.append_samples",
    "capture.ask",
    "capture.create_block_tracks",
    "capture.create_tracks",
    "capture.fields",
    "capture.find",
    "capture.finish",
    "capture.item",
    "capture.items",
    "capture.live",
    "capture.measure",
    "capture.questions",
    "capture.record",
    "capture.recorded",
    "capture.samples",
    "capture.save_span",
    "capture.state",
    "capture.stop",
    "capture.summary",
    "capture.tracks",
    "capture.value_at",
    "capture.values_at",
    "capture.wait_item",
    "data.append",
    "data.create",
    "data.create_whole",
    "data.finish",
    "hub.pin",
    "hub.remove",
    "hub.roles",
    "layouts.close_widget",
    "layouts.current",
    "layouts.open_widget",
    "layouts.panel_lanes",
    "layouts.reveal",
    "layouts.set_panel_lane",
    "layouts.set_xy_grid",
    "layouts.set_xy_screen",
    "layouts.set_xy_selection",
    "layouts.set_xy_tube",
    "layouts.widgets",
    "library.board",
    "library.board_pins",
    "library.boards",
    "library.decoder",
    "library.decoders",
    "library.regmap",
    "library.regmaps",
    "scripts.check",
    "scripts.create",
    "scripts.edit",
    "scripts.entries.bench_report",
    "scripts.entries.change",
    "scripts.entries.check",
    "scripts.entries.checks",
    "scripts.entries.here",
    "scripts.entries.list",
    "scripts.entries.put",
    "scripts.entries.remove",
    "scripts.entries.run",
    "scripts.entries.stop_all",
    "scripts.follow",
    "scripts.get",
    "scripts.list",
    "scripts.output",
    "scripts.pause",
    "scripts.remove",
    "scripts.rename",
    "scripts.run",
    "scripts.runs",
    "scripts.status",
    "scripts.stop",
    "session.align",
    "session.analyses.absolute",
    "session.analyses.derivative",
    "session.analyses.difference",
    "session.analyses.drop",
    "session.analyses.integral",
    "session.analyses.keep",
    "session.analyses.list",
    "session.analyses.offers",
    "session.analyses.presets",
    "session.analyses.product",
    "session.analyses.ratio",
    "session.analyses.recompute",
    "session.analyses.scale",
    "session.analyses.set_span",
    "session.analyses.split",
    "session.analyses.start",
    "session.analyses.start_span",
    "session.analyses.sum",
    "session.attach",
    "session.bands.get",
    "session.bands.show",
    "session.compared",
    "session.current",
    "session.exports.defaults",
    "session.exports.formats",
    "session.exports.offers",
    "session.exports.preview",
    "session.exports.set_project_settings",
    "session.exports.table_offers",
    "session.exports.text",
    "session.fields.clear_axis",
    "session.fields.list",
    "session.fields.of_track",
    "session.fields.put_on_axis",
    "session.fields.remove_lane",
    "session.fields.show",
    "session.history.changes",
    "session.history.go_to",
    "session.history.redo",
    "session.history.revert",
    "session.history.steps",
    "session.history.undo",
    "session.jobs.cancel",
    "session.jobs.list",
    "session.jobs.one",
    "session.lanes.list",
    "session.lanes.pin",
    "session.lanes.place",
    "session.lanes.show",
    "session.lanes.size",
    "session.list",
    "session.new",
    "session.now",
    "session.project.close",
    "session.project.delete_off_timeline",
    "session.project.discard_and_close",
    "session.project.give_up_unwritten",
    "session.project.off_timeline",
    "session.project.storage",
    "session.reset_demo",
    "session.set_colour",
    "session.set_layout",
    "session.similar",
    "session.sources.attach_decoder",
    "session.sources.decoder_rate",
    "session.sources.delays",
    "session.sources.detach_decoder",
    "session.sources.lay_out",
    "session.sources.list",
    "session.splits.choose",
    "session.splits.read",
    "session.tab",
    "session.tapes.adopt",
    "session.tapes.extract",
    "session.tapes.far_files",
    "session.tapes.list",
    "session.tapes.move_runs",
    "session.tapes.on_no_tape",
    "session.tapes.remove",
    "session.tapes.remove_file_run",
    "session.tapes.rename",
    "session.threads.add_targets",
    "session.threads.comment",
    "session.threads.delete_items",
    "session.threads.edit",
    "session.threads.edit_items",
    "session.threads.list",
    "session.threads.remove_target",
    "session.threads.reply",
    "session.threads.resolve",
    "session.threads.set_marker_kind",
    "session.threads.user_items",
    "view.captioned",
    "view.follow",
    "view.following",
    "view.get",
    "view.glide",
    "view.jump_stretch",
    "view.link",
    "view.linked",
    "view.mark",
    "view.pause",
    "view.play",
    "view.play_stretch",
    "view.point",
    "view.presence",
    "view.select",
    "view.set_cursor",
    "view.show",
    "view.show_link",
    "view.show_target",
    "view.silence",
    "view.silenced",
    "view.solo",
    "view.soloed",
];

/// Whether the command `ids` lead to in `api` stays in the demo.
///
/// # Errors
///
/// Which command is not known to.
pub fn check(api: &ApiBundleOwned, ids: &[u32]) -> Result<(), String> {
    let of_a_device = |id| api.root.items.iter().any(|item| item.id.0 == id && item.ident == DEVICES);
    if ids.first().copied().is_some_and(of_a_device) {
        // a device's command has no name in this model
        return Ok(());
    }
    match named(api, ids) {
        Some(name) if STAYS.contains(&name.as_str()) => Ok(()),
        Some(name) => Err(format!(
            "`{name}` is not known to stay in the demo: a script tried there reaches no file, no network and no other device"
        )),
        None => Err("a script tried on the demo calls only commands known to stay there".to_owned()),
    }
}

/// The dotted path of the item `ids` name in `api`; `None` for none at all.
fn named(api: &ApiBundleOwned, ids: &[u32]) -> Option<String> {
    let chain = api.item_chain(ids)?;
    let names: Vec<&str> = chain.iter().map(|(item, _)| item.ident.as_str()).collect();
    Some(names.join("."))
}

#[cfg(test)]
mod tests {
    use super::{STAYS, check};
    use crate::Table;
    use crate::fake::api;
    use std::sync::Arc;
    use sw_api_types::Effects;
    use ww_self::ApiBundleOwned;

    /// Every command of `api`, with the ids that lead to it.
    fn commands(api: &Arc<ApiBundleOwned>) -> (Table, Vec<(String, Vec<u32>)>) {
        let mut table = Table::default();
        table.add("", &[], api);
        assert!(!table.is_cut(), "the table holds every command");
        let paths = table.iter().map(|command| {
            let ids = table.find(&command.path).expect("the app's own commands lie in no array").ids;
            (command.path.clone(), ids)
        });
        let paths = paths.collect();
        (table, paths)
    }

    #[test]
    fn of_all_commands_only_the_listed_ones_pass() {
        let api = api();
        let (_, paths) = commands(&api);
        for (path, ids) in &paths {
            let listed = STAYS.contains(&path.as_str());
            assert_eq!(check(&api, ids).is_ok(), listed, "`{path}`");
        }
        let passed = paths.iter().filter(|(_, ids)| check(&api, ids).is_ok()).count();
        assert_eq!(passed, STAYS.len(), "each name listed is a command, and is listed once");
        assert!(passed < paths.len(), "some leave the demo");
    }

    #[test]
    fn a_command_nobody_listed_is_refused() {
        let mut later = ApiBundleOwned::clone(&api());
        let session = later.root.items.iter_mut().find(|item| item.ident == "session").expect("the sessions");
        // the same commands under a name of a later version
        session.ident = "later".to_owned();
        let later = Arc::new(later);
        let (_, paths) = commands(&later);
        let new: Vec<_> = paths.iter().filter(|(path, _)| path.starts_with("later.")).collect();
        assert!(!new.is_empty(), "there are new commands");
        for (path, ids) in new {
            let refused = check(&later, ids).expect_err("it is not listed");
            assert!(refused.contains(path), "the refusal names `{path}`: {refused}");
        }
        assert!(check(&later, &[u32::MAX]).is_err(), "an id the model does not know");
        assert!(check(&later, &[]).is_err(), "no id at all");
    }

    #[test]
    fn no_listed_command_takes_a_path_or_keeps_or_sends_anything() {
        let (table, _) = commands(&api());
        for name in STAYS {
            let command = table.command(name).expect("a command");
            // an entry of the project has a path too, which is no file
            let is_entry = name.starts_with("data.") || *name == "session.exports.table_offers";
            assert!(is_entry || !command.args().contains(&"path"), "`{name}` takes a path");
            for effect in [Effects::PERSIST, Effects::OUTBOUND, Effects::PERMANENT, Effects::RESET] {
                assert!(!command.effects.contains(effect), "`{name}` has the effect {effect:?}");
            }
        }
    }
}
