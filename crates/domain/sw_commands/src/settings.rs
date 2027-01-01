//! The settings of the program the sessions follow, handed over at the start and after each change.

use crate::commands::Commands;
use std::sync::Arc;
use sw_api_types::SessionId;
use sw_session_host::lock::locked;
use sw_settings::project_keys::{Base, Became, ProjectValue};
use sw_settings::{DataAsk, Settings};

impl Commands {
    /// Takes `base` as the app's settings, at the start and after each change; a project's lie on top of them in its own
    /// session (DATA-1).
    pub fn use_settings(&self, base: Base) {
        locked(&self.process.settings).use_base(base);
    }

    /// The settings that hold in `session`: the app's, with those of its project.
    pub fn settings_of(&self, session: SessionId) -> Arc<Settings> {
        locked(&self.process.settings).settings_of(session)
    }

    /// How the timeline draws in `session`, where its project says so; none leaves it to the app's settings.
    pub fn own_timeline(&self, session: SessionId) -> Option<sw_settings::TimelineSettings> {
        locked(&self.process.settings).own(session, "timeline").map(|settings| settings.timeline)
    }

    /// What the project of `session` sets, each with what became of it (DATA-11).
    pub fn project_values(&self, session: SessionId) -> Vec<(ProjectValue, Became)> {
        let settings = locked(&self.process.settings);
        settings.values_of(session).map(|(value, became)| (value.clone(), became.clone())).collect()
    }

    /// Groups the sessions' runs into tapes and bounds how many may be open at once, as `settings` says (PLAT-8).
    pub fn use_session_settings(&self, settings: sw_settings::SessionSettings) {
        *locked(&self.process.tape_settings) = settings;
    }

    /// Keeps the analyses' results in a save as `settings` say (TL-230): a result begun from now on is written into
    /// the project or held in RAM by its kind's setting, and the next save of a project on disk keeps an unsaved one
    /// the setting now saves. The compute pool of the process has as many threads as they say from now on (PLAT-88).
    pub fn use_analysis_settings(&self, settings: sw_settings::AnalysisSettings) {
        *locked(&self.process.analysis) = settings;
        let chosen = settings.threads.chosen().map(|threads| u32::try_from(threads.get()).unwrap_or(u32::MAX));
        sw_compute::shared().set_threads(chosen.map_or_else(sw_compute::machine_threads, sw_compute::Count::new));
    }

    /// Takes `settings` as the program's own of every export, which a project's go before (FILE-15), and lists the module
    /// programs on PATH or not, as they say (DATA-24).
    pub fn use_export_settings(&self, settings: &sw_settings::ExportsSettings) {
        locked(&self.process.exports).clone_from(settings);
        #[cfg(not(target_arch = "wasm32"))]
        self.process.export_modules.use_answer_max(settings.answer_max);
        #[cfg(not(target_arch = "wasm32"))]
        self.process.export_modules.programs().use_path(settings.path_programs);
    }

    /// Lets agents and tools read and write files as far as `settings` reach (AI-9), and has them ask before the acts on data
    /// it lists (DATA-9).
    pub fn use_agents_settings(&self, settings: sw_settings::AgentsSettings) {
        let reach = sw_actors::Reach {
            read_anywhere: settings.read_anywhere,
            write_anywhere: settings.write_anywhere,
        };
        self.process.actors.set_reach(reach);
        let asks = |act| settings.data_asks.has(act);
        *locked(&self.process.data_rules) = sw_actors::DataRules {
            remove: asks(DataAsk::Remove),
            take_out: asks(DataAsk::TakeOut),
            read_file: asks(DataAsk::ReadFile),
        };
    }
}
