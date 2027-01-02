//! Typed app settings, loaded in layers so that old files keep loading (PLAT-18).
//!
//! [Settings] declares every setting: its default comes from `Default`, its doc line from the doc comment, and its
//! type checks the value. [tool] hands the declaration to `vc_settings`, which merges the defaults, the system, user
//! and project files `scopewright.toml`, the `SCOPEWRIGHT_*` environment variables and the flags, the later over
//! the earlier, and names the origin of every value. A key this version does not know is skipped with a warning. The Settings window writes a change into the user file.

mod agents;
mod analysis;
mod bursts;
mod bursts_read;
mod calls;
mod data;
mod exports;
mod live;
mod log;
mod marker_key;
mod mcp;
pub mod project_keys;
mod projects;
mod record;
mod scripts;
mod session;
mod share;
mod start;
mod timeline;
mod undo;
mod updates;
mod video;

pub use agents::AgentsSettings;
pub use analysis::{AddedRun, AnalysisKind, AnalysisSettings, ComputeThreads, SaveData};
pub use bursts::{BurstsPreset, BurstsSettings, Db, Thresholds};
pub use bursts_read::{PresetsAlone, UnreadValue, presets_tool};
pub use calls::{CallsSettings, SlowFrame};
pub use data::{DataAsk, DataAsks, DataSettings, PathsMax};
pub use exports::ExportsSettings;
pub use live::LiveSettings;
pub use log::LogSettings;
pub use marker_key::MarkerKey;
pub use mcp::{McpSettings, ReplySize};
pub use projects::{ProjectsSettings, SimilarOpens};
pub use record::{RecordRate, RecordSettings};
pub use scripts::{ConfirmScript, ScriptEnd, ScriptsSettings};
pub use session::{Bytes, MACHINE_BYTES_UNKNOWN, MemoryFull, MemoryMax, SessionSettings, SpillBytes, SpillIdle};
pub use share::{ShareLife, ShareRelay, ShareSettings, ShareUpload};
pub use start::{StartPlays, StartSettings};
pub use timeline::{CardUpdate, FoldedHeight, SpectrogramLevels, SpotlightAnimation, TimelineSettings, TorchWidth, XySamplesMax};
pub use undo::{EditKind, UndoSettings};
pub use updates::{UpdatesChannel, UpdatesMode, UpdatesSettings};
pub use video::VideoSettings;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use vc_settings::{MustUnderstand, Tool};

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_paths as _;

/// The name of the settings files, `scopewright.toml`, and the prefix of the variables, `SCOPEWRIGHT_`.
pub const TOOL: &str = "scopewright";

/// Every setting of the app.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
pub struct Settings {
    /// How agents reach the app over MCP.
    pub mcp: McpSettings,
    /// Where agents may read and write files (AI-9).
    pub agents: MustUnderstand<AgentsSettings>,
    /// What a person's scripts may do without a question, and what they leave behind (SCR-1).
    pub scripts: MustUnderstand<ScriptsSettings>,
    /// What the bursts lanes offer (TL-15).
    pub bursts: BurstsSettings,
    /// How a session groups its runs into tapes, when its data in RAM moves to disk, and how much RAM it may hold
    /// (PLAT-8).
    pub session: SessionSettings,
    /// How the panels' calls run on the session runtime, are tried again and are logged when slow (PLAT-53).
    pub calls: CallsSettings,
    /// How the window opens projects (PLAT-8).
    pub projects: ProjectsSettings,
    /// What a save keeps of the derived tracks the analyses compute (TL-230).
    pub analysis: AnalysisSettings,
    /// How the app looks for a newer release and keeps the releases before it (PLAT-48).
    pub updates: UpdatesSettings,
    /// What the start page shows while the session has no track (PLAT-56).
    pub start: StartSettings,
    /// How the timeline draws its lanes where a lane sets nothing of its own (TL-304).
    pub timeline: TimelineSettings,
    /// How exported files are written where the project sets nothing of its own (FILE-15).
    pub exports: ExportsSettings,
    /// What a sound card records at first, and when the Record panel calls a level fine (REC-3, REC-14).
    pub record: RecordSettings,
    /// When a file kept in a project asks, and how much a project may hold beside its recordings (DATA-1).
    pub data: DataSettings,
    /// Which edits undo leaves alone (DATA-1).
    pub undo: UndoSettings,
    /// How much RAM the live values of the open panels take (REC-25).
    pub live: LiveSettings,
    /// What the film tool starts with (PLAT-82).
    pub video: VideoSettings,
    /// How a project is shared by link, and how much its guests may take (SHR-1).
    pub share: MustUnderstand<ShareSettings>,
    /// How the firmware file that reads a device's log is found (LOG-1).
    pub log: MustUnderstand<LogSettings>,
}

impl Settings {
    /// Where agents may read and write files: the section, or [AgentsSettings::HELD] while it is held.
    pub fn agents(&self) -> AgentsSettings {
        match self.agents.get() {
            Ok(agents) => *agents,
            Err(_held) => AgentsSettings::HELD,
        }
    }

    /// How a person's scripts run: the section, or [ScriptsSettings::HELD] while it is held.
    pub fn scripts(&self) -> ScriptsSettings {
        match self.scripts.get() {
            Ok(scripts) => *scripts,
            Err(_held) => ScriptsSettings::HELD,
        }
    }

    /// How projects are shared by link; `None` while the section is held, and nothing is shared then.
    pub fn share(&self) -> Option<&ShareSettings> {
        self.share.get().ok()
    }

    /// Whether the released firmware file of a device is fetched without a click; not while the section is held.
    pub fn fetches_firmware_files(&self) -> bool {
        self.log.get().is_ok_and(|log| log.fetch_firmware_files)
    }
}

/// The settings of Scopewright `version` with their schema; `version` is named where a file has a key it does not
/// know.
pub fn tool(version: &str) -> Tool<Settings> {
    Tool::new(TOOL, version)
}

#[cfg(test)]
mod tests {
    use super::{Settings, tool};
    use vc_settings::Layer;

    #[test]
    fn every_setting_has_a_doc_line_and_a_default() {
        let keys = tool("0.0.0").keys();
        let names: Vec<&str> = keys.iter().map(|k| k.key.as_str()).collect();
        let expected = [
            "mcp.socket",
            "mcp.list_page_max",
            "mcp.batch_max",
            "mcp.reply_max",
            "mcp.greet",
            "mcp.remote_port",
            "agents.read_anywhere",
            "agents.write_anywhere",
            "agents.data_asks",
            "scripts.confirm",
            "scripts.at_end",
            "bursts.presets",
            "session.new_tape_offer_bytes",
            "session.import_spill_bytes",
            "session.spill_bytes",
            "session.spill_idle",
            "session.memory_max",
            "session.memory_full",
            "session.memory_warn",
            "session.added_max",
            "session.open_max",
            "session.untitled_keep_days",
            "session.fold_from",
            "session.threads",
            "session.adc_read_every_ms",
            "calls.calls_max",
            "calls.follows_max",
            "calls.follow_queue_max",
            "calls.slow_after",
            "calls.poll_slow",
            "calls.tries_max",
            "calls.retry_wait",
            "calls.retry_wait_max",
            "calls.slow_frame",
            "projects.similar_opens",
            "analysis.threads",
            "analysis.spectrogram.save",
            "analysis.spectrogram.added",
            "analysis.bursts.save",
            "analysis.bursts.added",
            "analysis.rate.save",
            "analysis.rate.added",
            "analysis.filter.save",
            "analysis.filter.added",
            "analysis.heat_map.save",
            "analysis.heat_map.added",
            "analysis.packets.save",
            "analysis.packets.added",
            "analysis.burst_groups.save",
            "analysis.burst_groups.added",
            "analysis.operator.save",
            "analysis.operator.added",
            "analysis.script.save",
            "analysis.script.added",
            "updates.mode",
            "updates.channel",
            "updates.check_interval_hours",
            "updates.keep_releases",
            "updates.download_max",
            "updates.start_delay",
            "updates.connect_timeout",
            "updates.manifest_timeout",
            "updates.stall_timeout",
            "start.page",
            "start.demo_loop",
            "start.script_tour",
            "timeline.spectrogram_levels",
            "timeline.fold_lanes",
            "timeline.folded_height",
            "timeline.spotlight",
            "timeline.spotlight_animation",
            "timeline.torch_width",
            "timeline.card_update",
            "timeline.xy_samples_max",
            "timeline.marker_key",
            "exports.groups",
            "exports.answer_max",
            "exports.path_programs",
            "record.default_rate",
            "record.level_from",
            "record.level_to",
            "record.level_window",
            "record.level_hold",
            "data.ask_above",
            "data.keep_free",
            "data.paths_max",
            "undo.step_over",
            "live.memory",
            "video.frame_rate",
            "video.pointer",
            "video.sound",
            "video.card",
            "share.relay",
            "share.life",
            "share.keep",
            "share.guests_max",
            "share.asking_max",
            "share.unproven_max",
            "share.proof_wait",
            "share.requests_max",
            "share.ranges_max",
            "share.answer_max",
            "share.upload",
            "share.name_max",
            "share.cache_max",
            "share.show_cursors",
            "share.send_cursor",
            "log.fetch_firmware_files",
        ];
        assert_eq!(names, expected);
        for key in &keys {
            assert!(!key.doc.is_empty(), "{} has a doc line", key.key);
            assert!(key.default.is_some(), "{} has a default", key.key);
        }
        assert_eq!(keys[0].env, "SCOPEWRIGHT_MCP_SOCKET");
    }

    #[test]
    fn a_file_turns_the_slow_frame_log_off_or_sets_its_threshold() {
        use super::SlowFrame;
        use exact_units::Millis;
        let tool = tool("0.0.0");
        let loaded = tool
            .layers()
            .text(Layer::User, "/u/scopewright.toml", "[calls]\nslow_frame = \"off\"\n")
            .load()
            .expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.settings.calls.slow_frame.millis(), None);
        let file = "[calls]\nslow_frame = { millis = 120 }\nretry_wait = 100\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert_eq!(loaded.settings.calls.slow_frame, SlowFrame::Millis(Millis::new(120)));
        assert_eq!(loaded.settings.calls.retry_wait, Millis::new(100));
    }

    #[test]
    fn a_file_sets_the_ram_limit_in_bytes_or_as_a_share() {
        use super::{Bytes, MemoryFull, MemoryMax, SpillBytes, SpillIdle};
        use exact_units::Secs;
        let tool = tool("0.0.0");
        let file = "[session]\nspill_bytes = { bytes = 1048576 }\nspill_idle = { secs = 60 }\nmemory_max = { bytes = 67108864 }\nmemory_full = \"drop_oldest\"\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.settings.session.spill_bytes, SpillBytes::Bytes(Bytes::new(1 << 20)));
        assert_eq!(loaded.settings.session.spill_idle, SpillIdle::Secs(Secs::new(60)));
        assert_eq!(loaded.settings.session.memory_full, MemoryFull::DropOldest);
        assert_eq!(loaded.settings.session.memory_max, MemoryMax::Bytes(Bytes::new(64 << 20)));
        let file = "[session]\nmemory_max = { share = 50 }\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert_eq!(loaded.settings.session.memory_max.bytes(Some(Bytes::new(1000))), Bytes::new(500));
    }

    #[test]
    fn a_file_sets_what_a_save_keeps_of_each_analysis() {
        use super::{Bytes, SaveData};
        let tool = tool("0.0.0");
        let file = "[analysis.spectrogram]\nsave = { under = 1048576 }\n[analysis.rate]\nsave = \"never\"\nadded = \"wait\"\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.settings.analysis.spectrogram.save, SaveData::Under(Bytes::new(1 << 20)));
        assert_eq!(loaded.settings.analysis.rate.save, SaveData::Never);
        assert_eq!(loaded.settings.analysis.bursts.save, SaveData::Always, "the default stays");
        assert_eq!(loaded.settings.analysis.rate.added, super::AddedRun::Wait);
    }

    #[test]
    fn a_file_sets_the_relay_and_the_limits_of_sharing() {
        use super::{Bytes, ShareLife, ShareRelay, ShareUpload};
        let file = "[share]\nrelay = { url = \"https://relay.example\" }\nlife = \"until_ended\"\nupload = { bytes_per_second = 1000 }\n";
        let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        let share = loaded.settings.share().expect("the section is understood");
        assert_eq!(share.relay, ShareRelay::Url("https://relay.example".to_owned()));
        assert_eq!(share.life, ShareLife::UntilEnded);
        assert_eq!(share.upload, ShareUpload::BytesPerSecond(Bytes::new(1000)));
        assert_eq!(share.guests_max.get(), 8, "the default stays");
    }

    #[test]
    fn a_share_section_with_an_unknown_value_shares_nothing() {
        let file = "[share]\nrelay = \"of\"\n";
        let loaded = tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", file).resolve();
        assert!(loaded.settings.share().is_none(), "a relay the person turned off is not used by a slip");
    }

    #[test]
    fn a_file_turns_updates_to_the_beta_channel_and_off() {
        use super::{UpdatesChannel, UpdatesMode};
        let tool = tool("0.0.0");
        let file = "[updates]\nmode = \"off\"\nchannel = \"beta\"\ncheck_interval_hours = 0\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(loaded.settings.updates.mode, UpdatesMode::Off);
        assert_eq!(loaded.settings.updates.channel, UpdatesChannel::Beta);
        assert_eq!(loaded.settings.updates.check_interval.get(), 0);
        assert_eq!(loaded.settings.updates.keep_releases.get(), 3, "the default stays");
    }

    #[test]
    fn a_file_turns_updates_to_nightly_and_a_channel_unknown_leaves_the_default() {
        use super::UpdatesChannel;
        let tool = tool("0.0.0");
        let load = |channel: &str| {
            let file = format!("[updates]\nchannel = \"{channel}\"\nkeep_releases = 5\n");
            tool.layers().text(Layer::User, "/u/scopewright.toml", &file).resolve()
        };
        let nightly = load("nightly");
        assert!(nightly.problems.is_empty(), "{:?}", nightly.problems);
        assert_eq!(nightly.settings.updates.channel, UpdatesChannel::Nightly);
        // as the window of a release from before the nightly channel reads "nightly": it goes on with stable
        let unknown = load("hourly");
        assert_eq!(unknown.problems.len(), 1, "{:?}", unknown.problems);
        assert_eq!(unknown.settings.updates.channel, UpdatesChannel::Stable);
        assert_eq!(unknown.settings.updates.keep_releases.get(), 5, "the other values stay");
        // its command line refuses the file instead
        let file = "[updates]\nchannel = \"hourly\"\n";
        assert!(tool.layers().text(Layer::User, "/u/scopewright.toml", file).load().is_err());
    }

    #[test]
    fn the_defaults_load_without_a_layer() {
        let tool = tool("0.0.0");
        let loaded = tool.layers().load().expect("the defaults load");
        assert_eq!(loaded.settings, Settings::default());
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
    }

    #[test]
    fn a_file_and_the_environment_change_what_they_set() {
        let tool = tool("0.0.0");
        let file = "[mcp]\nsocket = false\nbatch_max = 8\n";
        let env = |k: &str| (k == "SCOPEWRIGHT_MCP_BATCH_MAX").then(|| "16".into());
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).env(env).load().expect("it loads");
        assert!(!loaded.settings.mcp.socket, "the file turns the socket off");
        assert_eq!(loaded.settings.mcp.batch_max.get(), 16, "the environment over the file");
        assert_eq!(loaded.settings.mcp.reply_max, Settings::default().mcp.reply_max, "the rest stays");
        let origin = |key| loaded.origin(key).map(ToString::to_string).unwrap_or_default();
        assert_eq!(origin("mcp.socket"), "user file /u/scopewright.toml:2");
        assert_eq!(origin("mcp.batch_max"), "environment SCOPEWRIGHT_MCP_BATCH_MAX");
    }

    #[test]
    fn a_key_of_a_newer_version_is_skipped_with_a_warning() {
        let tool = tool("0.0.0");
        let file = "[mcp]\nsocket = false\nport = 4000\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert!(!loaded.settings.mcp.socket, "the known key still counts");
        let [warning] = &loaded.problems[..] else {
            panic!("one warning: {:?}", loaded.problems)
        };
        assert!(warning.to_string().contains("unknown key `mcp.port`"), "{warning}");
    }

    #[test]
    fn agents_read_anywhere_and_write_inside_by_default() {
        use super::AgentsSettings;
        let loaded = tool("0.0.0").layers().load().expect("the defaults load");
        assert_eq!(loaded.settings.agents(), AgentsSettings::default());
        assert!(loaded.settings.agents().read_anywhere);
        assert!(!loaded.settings.agents().write_anywhere);
    }

    #[test]
    fn the_user_file_turns_the_agents_reach_both_ways() {
        use super::AgentsSettings;
        let tool = tool("0.0.0");
        let file = "[agents]\nread_anywhere = false\nwrite_anywhere = true\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).load().expect("it loads");
        assert!(loaded.problems.is_empty(), "{:?}", loaded.problems);
        assert_eq!(
            loaded.settings.agents(),
            AgentsSettings {
                read_anywhere: false,
                write_anywhere: true,
                ..AgentsSettings::default()
            }
        );
    }

    #[test]
    fn a_checkout_cannot_turn_the_questions_of_scripts_off() {
        use super::{ConfirmScript, ScriptsSettings};
        let tool = tool("0.0.0");
        let never = "[scripts]\nconfirm = \"never\"\n";
        let loaded = tool.layers().text(Layer::Project, "/p/scopewright.toml", never).load().expect("it loads");
        assert_eq!(loaded.settings.scripts(), ScriptsSettings::HELD, "a checkout's file sets no rights");
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", never).load().expect("it loads");
        assert_eq!(loaded.settings.scripts().confirm, ConfirmScript::Never, "the person's own file does");
    }

    #[test]
    fn only_the_person_lets_firmware_files_be_fetched_by_themselves() {
        let tool = tool("0.0.0");
        assert!(!super::Settings::default().fetches_firmware_files(), "off until the person turns it on");
        let on = "[log]\nfetch_firmware_files = true\n";
        let loaded = tool.layers().text(Layer::Project, "/p/scopewright.toml", on).load().expect("it loads");
        assert!(!loaded.settings.fetches_firmware_files(), "a checkout's file sets no rights");
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", on).load().expect("it loads");
        assert!(loaded.settings.fetches_firmware_files(), "the person's own file does");
    }

    #[test]
    fn a_held_agents_section_keeps_agents_inside() {
        use super::AgentsSettings;
        let tool = tool("0.0.0");
        let project = "[agents]\nwrite_anywhere = true\n";
        let loaded = tool.layers().text(Layer::Project, "/p/scopewright.toml", project).load().expect("it loads");
        assert_eq!(loaded.settings.agents(), AgentsSettings::HELD, "a checkout's file sets no rights");
        assert!(!loaded.problems.is_empty(), "the hold is named");
        let user = "[agents]\nwrite_anywhere = true\nexec_anywhere = true\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", user).load().expect("it loads");
        assert_eq!(loaded.settings.agents(), AgentsSettings::HELD, "an unknown key holds it whole");
    }

    #[test]
    fn a_zero_limit_is_left_out_and_named() {
        let tool = tool("0.0.0");
        let file = "[mcp]\nbatch_max = 0\n";
        let loaded = tool.layers().text(Layer::User, "/u/scopewright.toml", file).resolve();
        assert_eq!(loaded.settings.mcp.batch_max, Settings::default().mcp.batch_max, "the default stays");
        let [problem] = &loaded.problems[..] else {
            panic!("one problem: {:?}", loaded.problems)
        };
        assert!(problem.to_string().contains("mcp.batch_max"), "{problem}");
    }
}
