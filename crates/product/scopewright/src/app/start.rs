//! What the start of the app gives the session: the settings read from their files.

use std::sync::{Arc, LazyLock};
use sw_commands::Commands;
use ve_app::Shell;
use ve_basics::StartupGuard;
use ve_dash::{Message, MessageHandle};
use ve_native::WindowCx;
use ve_theme::Tone;

use crate::arrange::Arrangements;
use crate::report::Reports;
use crate::settings::Layered;
use sw_scene_ui::pictures::Pictures;

/// The text of the shipped start page as a script, one for all frames.
static SHIPPED: LazyLock<Arc<str>> = LazyLock::new(|| sw_script_ui::START_PAGE.text.into());

/// The words of the bottom bar's item for a run that the desktop ended.
const DESKTOP_ENDED: &str = "The desktop ended the last run";

/// Gives `commands` what lays tiles out, takes pictures and makes reports in the windows of `cc`.
pub(super) fn give_desks(cc: &WindowCx<'_>, commands: &Commands) -> (Arrangements, Pictures, Reports) {
    let (arrangements, arranger) = Arrangements::new(&cc.egui_ctx);
    commands.use_arranger(arranger);
    let (pictures, photographer) = Pictures::new(&cc.egui_ctx, cc.render_state.clone());
    commands.use_photographer(photographer);
    let (reports, desk) = Reports::new(&cc.egui_ctx, cc.render_state.clone());
    commands.use_report_desk(desk);
    (arrangements, pictures, reports)
}

/// Gives `commands` the settings of `layered`. Each problem of a setting is a warning in the bottom bar of `shell`.
/// Answers those of the bursts presets, as [give_bursts] does.
pub(super) fn give_settings(commands: &Commands, layered: &Layered, shell: &Shell) -> Vec<MessageHandle> {
    for problem in layered.problems() {
        warn(shell, &problem);
    }
    let settings = layered.settings();
    let told = give_bursts(commands, settings, shell);
    commands.use_settings(base(layered));
    commands.use_session_settings(settings.session);
    commands.use_analysis_settings(settings.analysis);
    commands.use_export_settings(&settings.exports);
    commands.use_agents_settings(settings.agents());
    give_scripts(commands, settings);
    told
}

/// The settings of `layered`, for those of a project to lie on.
pub(super) fn base(layered: &Layered) -> sw_settings::project_keys::Base {
    sw_settings::project_keys::Base::new(layered.settings().clone(), layered.entries())
}

/// Gives `commands` the bursts presets of `settings`. Each value of one that could not be read and each preset left out is
/// a warning in the bottom bar of `shell`; they are answered, to withdraw once the presets change.
pub(super) fn give_bursts(commands: &Commands, settings: &sw_settings::Settings, shell: &Shell) -> Vec<MessageHandle> {
    let left_out = commands.use_bursts_presets(&settings.bursts);
    let unread = settings.bursts.unread().map(|unread| format!("{unread}; the default stands in for it"));
    let told = unread.map(|problem| warn(shell, &problem));
    told.chain(left_out.iter().map(|problem| warn(shell, problem))).collect()
}

/// Warns of a setting's `problem` in the bottom bar of `shell`.
fn warn(shell: &Shell, problem: &impl core::fmt::Display) -> MessageHandle {
    shell.messages().push(Message::new(Tone::Warn, format!("Settings: {problem}")))
}

/// Lets `commands` run scripts as `settings` say. A browser page has no process for a run, so there the
/// commands refuse, saying so (PLAT-6).
pub(super) fn give_scripts(commands: &Commands, settings: &sw_settings::Settings) {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let language = sw_script_process::Processes::beside_the_app(std::sync::Arc::new(sw_script_rhai::Rhai));
        commands.use_scripts(std::sync::Arc::new(language), settings.scripts());
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (commands, settings);
}

#[cfg(not(target_arch = "wasm32"))]
impl super::App {
    /// Uses the app's data `folder` for the start page of this PC and for the links to its projects.
    pub(super) fn use_folder(&mut self, ctx: &egui::Context, folder: std::path::PathBuf) {
        self.keep_start_page(ctx, folder.clone());
        self.share_by_links(ctx, folder);
    }

    /// The sharing of the main window, which holds the app's links.
    pub(crate) fn main_sharing(&mut self) -> &mut crate::sharing::Sharing {
        &mut self.main.sharing
    }

    /// Keeps the start page of this PC in `folder` and the person's settings (SCR-13). Without it the app plays the shipped
    /// one, or none.
    pub fn keep_start_page(&mut self, ctx: &egui::Context, folder: std::path::PathBuf) {
        let ctx = ctx.clone();
        let kept = crate::start_keeper::Kept::open(self.host.settings.clone(), folder, move || ctx.request_repaint());
        let kept = std::sync::Arc::new(kept);
        self.session.commands().use_start_keeper(kept.clone());
        self.start_kept = Some(kept);
    }
}

impl super::App {
    /// Tells the timelines of all windows which start page this PC shows.
    pub(super) fn give_start_page(&mut self, ctx: &egui::Context) {
        let plays = self.values.now().start.plays();
        sw_timeline_ui::allow_demo(ctx, plays == sw_settings::StartPlays::Shipped);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(kept) = &self.start_kept {
            kept.reached(ctx.input(|input| input.time));
            let shows = kept.shows(plays, self.session.commands());
            sw_timeline_ui::give_start_page(ctx, self.with_shipped(shows));
            return;
        }
        let no_scripts = self.session.commands().no_scripts();
        let shows = sw_timeline_ui::StartShows { plays, no_scripts, ..Default::default() };
        sw_timeline_ui::give_start_page(ctx, self.with_shipped(shows));
    }

    /// `shows` with the shipped page as a script, where the setting `start.script_tour` asks for it and scripts run. Else the
    /// shipped page is the demo loop, as in a browser.
    fn with_shipped(&mut self, mut shows: sw_timeline_ui::StartShows) -> sw_timeline_ui::StartShows {
        if self.values.now().start.script_tour && shows.no_scripts.is_none() {
            shows.shipped = Some(SHIPPED.clone());
        }
        shows
    }

    /// Says that the desktop ended the last run (PLAT-85), in the words `text`: in the bottom bar's messages, and in an item of
    /// the bar that stays until the person read it and offers to open the `projects` that were open, by their paths.
    pub fn tell_desktop_ended(&mut self, text: &str, projects: Vec<String>) {
        self.tell(text.to_owned());
        self.main.last_run.tell((DESKTOP_ENDED, text), projects);
    }
}

/// Warns that the last start failed before its window appeared, so the saved state was moved away.
pub(super) fn tell_recovered(shell: &Shell, guard: Option<&StartupGuard>) {
    if let Some(moved) = guard.and_then(|g| g.recovered.as_ref()) {
        shell.messages().push(Message::new(
            Tone::Warn,
            format!(
                "The last start failed before the window appeared: the saved state moved to {} and the app \
                 started with defaults",
                moved.display()
            ),
        ));
    }
}
