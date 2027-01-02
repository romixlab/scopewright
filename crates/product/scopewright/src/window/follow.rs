//! What a window does with what the person did in it: on the bottom bar, in the menus, on the tabs, on a page, or by a drop.

use super::{Asked, Window};
use crate::pages::Page;
use crate::{edit, project_settings, record, sharing, storage_page, tiler};
use eframe::egui;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_session_api::DemoKind;
use sw_data_ui::{DataWish, TimelineWish};
use sw_module_menus::Runs;
use sw_session_ui::PickKind;
use ve_app::ShellOutput;
use ve_basics::actions::Fired;
use ve_dash::BarOutput;

/// How a span of the timeline becomes a table.
const FROM_SELECTION: &str = "Drag along a lane, right-click what is selected and choose Make a table";

impl Window {
    /// Opens the import window of each file picked for the project's data, and shows the one of the project in front.
    pub(super) fn follow_data(&mut self, ctx: &egui::Context) {
        for file in self.files.take_data() {
            if let Err(why) = self.data_imports.open(&self.commands, file) {
                self.warn(why);
            }
        }
        let notices = self.data_imports.ui(ctx, &self.commands);
        self.tell(notices);
        for (name, opened) in self.data_imports.take_sounds() {
            self.files.follow_read(ctx, self.shell.jobs(), name.into(), opened);
        }
        let notices = self.outside.ui(ctx, &self.commands, &mut self.data_imports);
        self.tell(notices);
    }

    /// Has the Import menu show the importers there are, listed anew once a module came, went or was allowed (FILE-26).
    pub(super) fn follow_importers(&mut self) {
        let now = self.commands.modules_revision();
        if self.importers_of != Some(now) {
            self.files.use_importers(self.commands.importers());
            self.importers_of = Some(now);
        }
        self.files.show_importers(self.shell.actions_mut());
    }

    /// Has the menu of modules show the entries there are, listed anew once a module came, went or was allowed (DATA-25).
    pub(super) fn follow_module_menu(&mut self) {
        let now = (self.commands.modules_revision(), self.files.blocked(PickKind::Importer));
        if self.module_menu_of != Some(now) {
            sw_module_menus::in_menu_bar(self.shell.actions_mut(), &self.commands.module_entries(), now.1);
            self.module_menu_of = Some(now);
        }
    }

    /// Runs the entry `key` of a module's menu `id` as the app's own menu runs it; whether it is such a menu.
    fn took_module_entry(&mut self, ctx: &egui::Context, (id, key): (&str, &str)) -> bool {
        let Some(chosen) = sw_module_menus::chosen_in_menu_bar(&self.commands.module_entries(), (id, key)) else {
            return false;
        };
        match chosen {
            Ok(Runs::Reader(named)) => self.files.ask_importer(&format!("{}/{}", named.module.as_str(), named.id.as_str())),
            Ok(Runs::Call(entry)) => self.call_module(ctx, entry),
            Ok(Runs::Step(_) | Runs::Pipeline(_) | Runs::Export(_)) => {
                self.warn("This entry needs something to run on: right-click a lane or a table and choose it there".to_owned());
            }
            Err(why) => self.warn(format!("The entry was not run: {why}")),
        }
        true
    }

    /// Follows a pick of an importer in the command palette.
    pub(super) fn follow_importer(&mut self, out: &ShellOutput) {
        let picked = out.palette_picked.as_ref().filter(|picked| picked.group == sw_session_ui::IMPORTERS_GROUP);
        if let Some(picked) = picked {
            self.files.ask_importer(&picked.id);
        }
    }

    /// Takes the files dropped on the window: on the Data page into the project's data, but for those
    /// that open as anywhere else: a project, a sound, a bug report.
    pub(super) fn take_drops(&mut self, ctx: &egui::Context) {
        if self.page() == Page::Data {
            let dropped = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
            let (opened, kept): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|file| self.files.opens(file.path()));
            let kept = kept.into_iter().map(|file| file.path().to_path_buf()).collect();
            for why in self.outside.dropped(&self.commands, &mut self.data_imports, kept) {
                self.warn(why);
            }
            ctx.input_mut(|input| input.raw.dropped_files = opened);
        }
        self.files.take_drops(ctx, |pos| drop_at(ctx, pos));
    }

    /// Follows the action of a message that offers a newer release (PLAT-48).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn follow_update_offer(&mut self, ctx: &egui::Context, did: &BarOutput) {
        let offered = self.updates.as_ref().zip(did.action.as_deref());
        if let Some(Err(why)) = offered.map(|(updates, action)| updates.fire(ctx, action)) {
            self.warn(why);
        }
    }

    /// Follows a click or a choice on the bottom bar.
    pub(super) fn follow_bar(&mut self, did: &BarOutput) {
        if let Some(clicked) = &did.clicked {
            self.follow_click(clicked);
        }
        if did.action.as_deref() == Some(tiler::UNDO) {
            let refused = self.tiler.undo();
            self.tell(refused);
        }
        if let Some(action) = &did.action {
            self.agents.open_at(action);
            self.links.follow(action);
        }
        let offered = did.action.as_deref() == Some(sw_session_ui::SAVE_AS);
        if self.keeper.take_save_as() || offered {
            self.fire(sw_session_ui::SAVE_AS);
        }
        // a choice of the bottom bar lists a few places: one past u8 is none of them
        if let Some((id, index)) = &did.chosen
            && let Ok(index) = u8::try_from(*index)
        {
            self.files.choose(id, sw_api::sw_api_types::ww_si::Index::new(index));
        }
    }

    /// Follows a click on the item `clicked` of the bottom bar.
    fn follow_click(&mut self, clicked: &str) {
        if clicked == edit::WAITING {
            self.agents.open();
        }
        if clicked == sharing::GUESTS {
            self.shell.chrome_mut().open_tool(sharing::SHARE_TOOL);
        }
        let pages = [
            (crate::drawing::KEY, crate::drawing::KEY),
            (sw_session_ui::STORAGE, storage_page::PAGE),
        ];
        if let Some((_, page)) = pages.into_iter().find(|(item, _)| clicked == *item) {
            self.shell.chrome_mut().open_settings(Some(page));
        }
        self.files.answer(clicked);
        self.dbc.answer(clicked);
    }

    /// Runs the actions `fired` in the menus, by a key or in the palette; the close of the project, if one asked for it.
    pub(super) fn follow_fired(&mut self, ctx: &egui::Context, fired: &[Fired]) -> Option<Asked> {
        let mut closes = None;
        for fired in fired {
            if self.took_fired(ctx, fired) {
                continue;
            }
            if fired.id == sw_session_ui::CLOSE {
                sw_timeline_ui::end_demo(ctx);
                closes = self.tabs.current().map(Asked::Close);
                continue;
            }
            self.fire(fired.id);
        }
        closes
    }

    /// Runs `fired` when a part of the window has it as its own: recording, the tools, the report, undo, what to keep, the projects, the agents.
    fn took_fired(&mut self, ctx: &egui::Context, fired: &Fired) -> bool {
        if fired.id == record::OPEN {
            self.record_at(ctx, None);
            return true;
        }
        if took_tool(ctx, fired) {
            return true;
        }
        if self.took_place(ctx, fired) {
            return true;
        }
        if self.undo.fire(ctx, fired) || self.keep_now.fire(ctx, fired) || self.tile_picture.fire(ctx, fired) {
            return true;
        }
        if let Some(key) = &fired.key {
            if self.files.fire_importer(fired.id, key) || self.took_module_entry(ctx, (fired.id, key)) {
                return true;
            }
            self.projects.pick(fired.id, key);
            return true;
        }
        self.took_agents(ctx, fired)
    }

    /// Runs `fired` when it opens a place of the shell: the Storage page, the Share panel, the dialog of a link, the report.
    fn took_place(&mut self, ctx: &egui::Context, fired: &Fired) -> bool {
        if fired.id == storage_page::OPEN {
            self.shell.chrome_mut().open_settings(Some(storage_page::PAGE));
            // this frame drew the windows as they were
            ctx.request_repaint();
            return true;
        }
        if fired.id == sharing::OPEN {
            sharing::open(ctx, &mut self.shell);
            return true;
        }
        if fired.id == crate::links::OPEN {
            self.links.ask();
            ctx.request_repaint();
            return true;
        }
        if fired.id == edit::REPORT {
            crate::report::open(ctx, None);
            return true;
        }
        false
    }

    /// Runs `fired` when it is an action of the agents.
    fn took_agents(&mut self, ctx: &egui::Context, fired: &Fired) -> bool {
        match self.agents.fire(fired.id, &mut self.shell) {
            // this frame drew the windows as they were
            Ok(true) => ctx.request_repaint(),
            Ok(false) => return false,
            Err(why) => self.warn(format!("Settings did not open: {why}")),
        }
        true
    }

    /// Follows a click on the empty timeline's ways to start; the page it shows, if any.
    pub(super) fn follow_start(&mut self, ctx: &egui::Context) -> Option<Page> {
        match sw_timeline_ui::take_start(ctx, |id| id == self.commands.focused())? {
            sw_timeline_ui::Start::OpenDevice => {
                if let Err(why) = self.starts.open_device() {
                    self.warn(why);
                }
            }
            sw_timeline_ui::Start::OpenProject => self.files.ask_project(),
            sw_timeline_ui::Start::ImportFile => self.files.ask_any(),
            sw_timeline_ui::Start::Demo => self.tabs.open_demo(DemoKind::Scenes),
            sw_timeline_ui::Start::DemoArm => self.tabs.open_demo(DemoKind::RobotArm),
            sw_timeline_ui::Start::Record => self.record_at(ctx, None),
            sw_timeline_ui::Start::Connect => return Some(Page::Devices),
        }
        None
    }

    /// Shows on the timeline what a table of the project leads to.
    fn follow_to_timeline(&mut self, ctx: &egui::Context, wish: TimelineWish) {
        match wish {
            TimelineWish::Moments(times) => {
                if let Err(why) = self.commands.show_moments(times.clock, (times.first, times.last)) {
                    self.warn(format!("The timeline stays where it is: {why}"));
                }
            }
            TimelineWish::Span(range) => {
                self.show_page(Page::Timeline);
                if let Err(why) = self.commands.show_span(range) {
                    self.warn(format!("The span is not shown: {why}"));
                }
            }
            TimelineWish::Selection => {
                self.show_page(Page::Timeline);
                sw_panels::notice::raise(ctx, "Select a span", FROM_SELECTION);
            }
        }
    }

    /// Takes `text` into the project's data, or what the clipboard holds.
    fn paste_data(&mut self, ctx: &egui::Context, text: Option<String>) {
        if let Err(why) = self.outside.paste(ctx, &self.commands, text) {
            self.warn(why);
        }
    }

    /// Puts the example data into the project in front.
    fn put_example_data(&mut self) {
        if let Err(why) = self.example_data.put(self.commands.focused()) {
            self.warn(why);
        }
    }

    /// Opens the tile of the table at `path`, which then opens its export window, with `format` chosen where one is named.
    #[cfg(not(target_arch = "wasm32"))]
    fn export_table(&mut self, ctx: &egui::Context, path: &DataPathOwned, format: Option<String>) {
        let project = self.commands.captures().store().project().id();
        sw_data_ui::export_entry(ctx, project, (path.clone(), format));
        crate::data_page::open_entry(&mut self.shell, path);
    }

    /// Opens the tile of the table at `path`; its button says why a web page exports nothing.
    #[cfg(target_arch = "wasm32")]
    fn export_table(&mut self, _ctx: &egui::Context, path: &DataPathOwned, _format: Option<String>) {
        crate::data_page::open_entry(&mut self.shell, path);
    }

    /// Opens the script that the timeline asked for.
    fn follow_script(&mut self, ctx: &egui::Context) {
        if let Some(script) = sw_script_track_ui::take_script(ctx, |id| id == self.commands.focused()) {
            crate::data_page::open_script(&mut self.shell, Some(script));
            ctx.request_repaint();
        }
    }

    /// Does what the Data page and the scripts on the timeline asked for.
    pub(super) fn follow_wish(&mut self, ctx: &egui::Context) {
        self.follow_script(ctx);
        let Some(wish) = sw_data_ui::take_wish(ctx, |id| id == self.commands.focused()) else {
            return;
        };
        match wish {
            DataWish::Import => self.files.ask_data(),
            DataWish::KeepFile => self.files.ask_file(),
            DataWish::Paste(text) => self.paste_data(ctx, text),
            DataWish::OnTimeline(wish) => self.follow_to_timeline(ctx, wish),
            DataWish::Example => self.put_example_data(),
            DataWish::Settings => self.shell.chrome_mut().open_settings(Some(project_settings::PAGE)),
            DataWish::Export(path) => self.export_table(ctx, &path, None),
            DataWish::ExportAs(path, format) => self.export_table(ctx, &path, Some(format)),
            DataWish::CallModule(path, entry) => self.call_about_table(ctx, path, entry),
            tile => self.open_tile_of(tile),
        }
        ctx.request_repaint();
    }

    /// Opens the tile that `wish` names; one that names none is done in [Self::follow_wish].
    fn open_tile_of(&mut self, wish: DataWish) {
        let shell = &mut self.shell;
        match wish {
            DataWish::Entry(path) => crate::data_page::open_entry(shell, &path),
            DataWish::Elsewhere(at) => crate::data_page::open_elsewhere(shell, &at),
            DataWish::Script(script) => crate::data_page::open_script(shell, script),
            DataWish::Step(paths) => crate::data_page::open_step(shell, &paths, None),
            DataWish::EachRecipe(paths) => crate::data_page::open_series(shell, &paths),
            DataWish::StepOf(path, step) => crate::data_page::open_step(shell, &[path], Some(step)),
            DataWish::Recipe(path) => crate::data_page::open_recipe(shell, &path),
            DataWish::Import
            | DataWish::KeepFile
            | DataWish::Paste(_)
            | DataWish::OnTimeline(_)
            | DataWish::Example
            | DataWish::Export(_)
            | DataWish::ExportAs(..)
            | DataWish::CallModule(..)
            | DataWish::Settings => {}
        }
    }

    /// Follows what the person did with the project tabs: focus one, close one (asking when unsaved), open one,
    /// move one to a window of its own or back. A close or a new project ends the demo loop for the run.
    pub(super) fn follow_tabs(&mut self, ctx: &egui::Context, did: &ve_theme::topbar::DocTabsOutput) -> Vec<Asked> {
        let mut asked = Vec::new();
        if let Some(key) = &did.picked {
            match self.tabs.session_of(key) {
                Some(id) if self.tabs.is_elsewhere(id) => asked.push(Asked::Raise(id)),
                _ => self.tabs.pick(key),
            }
        }
        if let Some(key) = &did.close {
            sw_timeline_ui::end_demo(ctx);
            match self.tabs.session_of(key) {
                Some(id) => asked.push(Asked::Close(id)),
                None => self.warn(format!("The tab {key} is gone: its session closed")),
            }
        }
        if let Some(rename) = &did.rename {
            self.tabs.rename(&rename.document, &rename.name);
        }
        if did.new {
            // The empty untitled session the loop played in is the new project: no second one opens beside it.
            let in_demo = self.tabs.current().is_some_and(|id| sw_timeline_ui::demo_plays_over(ctx, id));
            sw_timeline_ui::end_demo(ctx);
            if !in_demo {
                self.tabs.open_new();
            }
        }
        if let Some(pick) = &did.menu {
            asked.extend(self.follow_tab_menu(pick));
        }
        asked
    }

    /// Follows entry `pick` of a project tab's menu: move the project out or back, reset the demo, or give it a colour.
    fn follow_tab_menu(&mut self, pick: &ve_theme::topbar::DocMenuPick) -> Option<Asked> {
        match (pick.entry.as_str(), self.tabs.session_of(&pick.document)) {
            (entry, Some(id)) if entry == sw_session_ui::OWN_WINDOW.0 => Some(Asked::MoveOut(id)),
            (entry, Some(_)) if entry == sw_session_ui::BACK.0 => Some(Asked::Back),
            (entry, Some(id)) if entry == sw_session_ui::RESET_DEMO.0 => {
                self.tabs.reset_demo(id);
                None
            }
            (entry, Some(id)) => {
                if let Some(index) = sw_session_ui::colour_of(entry) {
                    self.tabs.set_colour(id, index);
                }
                None
            }
            (_, None) => {
                self.warn(format!("The tab {} is gone: its session closed", pick.document));
                None
            }
        }
    }
}

/// Where a file dropped at `pos` goes: onto the sound lane under it as its zone says, else from the time under it on
/// the timeline's lanes (FILE-4).
fn drop_at(ctx: &egui::Context, pos: egui::Pos2) -> sw_session_ui::DropAt {
    use sw_session_ui::{DropAt, Place};
    use sw_timeline_ui::Zone;
    if let Some(onto) = sw_timeline_ui::onto_at(ctx, pos) {
        let place = match onto.zone {
            Zone::At => Place::At,
            Zone::Append => Place::Append,
            Zone::FileTime => Place::FileTime,
            Zone::NewTrack => Place::NewTrack,
        };
        return DropAt::Onto { track: onto.track, place, at: onto.at };
    }
    sw_timeline_ui::time_at(ctx, pos).map_or(DropAt::Off, DropAt::Time)
}

/// Takes the tool that `fired` names, if it names one; a refusal is told.
fn took_tool(ctx: &egui::Context, fired: &Fired) -> bool {
    match sw_areas_ui::tools::fire(ctx, fired.id, sw_timeline_ui::has_timeline(ctx)) {
        Ok(taken) => taken,
        Err(why) => {
            sw_panels::notice::raise(ctx, "The tool was not taken", why);
            true
        }
    }
}
