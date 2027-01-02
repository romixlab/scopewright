//! The settings in layers (PLAT-18): `config show`, `config schema`, `check` and `--set` through the binary, each in
//! scratch folders for the user's config and the project, and the window's Agents page, which writes the user file.

use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use scopewright::{Layered, Sources};
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Output};
use sw_settings::{McpSettings, Settings, StartPlays, StartSettings};
use vc_settings::Files;

use crate::settled::TestSession;
use crate::ui::app_started;

/// A user's config folder and a project folder, each empty, for one run of the binary.
struct Scratch {
    home: tempfile::TempDir,
    project: tempfile::TempDir,
}

impl Scratch {
    fn new() -> Self {
        let home = tempfile::tempdir().expect("a scratch home");
        let project = tempfile::tempdir().expect("a scratch project");
        Self { home, project }
    }

    /// The user's settings file.
    fn user_file(&self) -> PathBuf {
        self.home.path().join("scopewright").join("scopewright.toml")
    }

    fn write_user(&self, text: &str) {
        let file = self.user_file();
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("the config folder");
        std::fs::write(file, text).expect("the user file");
    }

    fn write_project(&self, text: &str) -> PathBuf {
        let file = self.project.path().join("scopewright.toml");
        std::fs::write(&file, text).expect("the project file");
        file
    }

    /// Runs `scopewright args` in the project folder, with only `env` of the environment.
    fn run(&self, args: &[&str], env: &[(&str, &str)]) -> Output {
        let mut command = Command::new(env!("CARGO_BIN_EXE_scopewright"));
        command.args(args).current_dir(self.project.path()).env_clear();
        command.env("XDG_CONFIG_HOME", self.home.path()).env("HOME", self.home.path()).env("NO_COLOR", "1");
        command.envs(env.iter().copied()).output().expect("the program runs")
    }
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn a_settings_file_among_the_projects_of_the_app_is_not_read() {
    let mut scratch = Scratch::new();
    let home = tempfile::tempdir().expect("a scratch home");
    let projects = home.path().join("Scopewright").join("projects");
    std::fs::create_dir_all(&projects).expect("the projects folder");
    let shown = |scratch: &Scratch, args: &[&str]| {
        let ran = Command::new(env!("CARGO_BIN_EXE_scopewright"))
            .args(args)
            .current_dir(scratch.project.path())
            .env_clear()
            .env("XDG_CONFIG_HOME", home.path())
            .env("HOME", home.path())
            .env("USERPROFILE", home.path())
            .output()
            .expect("the program runs");
        assert!(ran.status.success(), "{}", text(&ran.stderr));
        text(&ran.stdout).lines().find(|line| line.starts_with("mcp.batch_max")).map(str::to_owned)
    };
    let show = ["config", "show"];
    scratch.write_project("[mcp]\nbatch_max = 17\n");
    assert_eq!(shown(&scratch, &show).as_deref(), Some("mcp.batch_max = 17"), "a folder elsewhere brings its own");
    scratch.project = tempfile::tempdir_in(&projects).expect("a folder of projects");
    let file = scratch.write_project("[mcp]\nbatch_max = 17\n");
    assert_ne!(shown(&scratch, &show).as_deref(), Some("mcp.batch_max = 17"));
    let named = ["--config", file.to_str().expect("a text"), "config", "show"];
    assert_eq!(shown(&scratch, &named).as_deref(), Some("mcp.batch_max = 17"), "unless the person names it");
}

#[test]
fn config_show_names_the_origin_of_each_value() {
    let scratch = Scratch::new();
    scratch.write_user("[mcp]\nsocket = false\nbatch_max = 8\n");
    let project = scratch.write_project("[mcp]\nbatch_max = 16\n");
    let ran = scratch.run(&["config", "show", "--origin"], &[("SCOPEWRIGHT_MCP_LIST_PAGE_MAX", "10")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let out = text(&ran.stdout);
    let user = scratch.user_file();
    let expected = [
        format!("mcp.socket = false  # user file {}:2", user.display()),
        "mcp.list_page_max = 10  # environment SCOPEWRIGHT_MCP_LIST_PAGE_MAX".to_owned(),
        format!("mcp.batch_max = 16  # project file {}:2", project.display()),
        "mcp.reply_max = 65536  # default".to_owned(),
        "mcp.greet = true  # default".to_owned(),
        "mcp.remote_port = 47290  # default".to_owned(),
        "agents.read_anywhere = true  # default".to_owned(),
        "agents.write_anywhere = false  # default".to_owned(),
        "agents.data_asks = []  # default".to_owned(),
        r#"scripts.confirm = "when_new"  # default"#.to_owned(),
        r#"scripts.at_end = "list_left_on"  # default"#.to_owned(),
        concat!(
            r#"bursts.presets = [{ name = "Ice crackle", channel = 0, short = "0.0001 s", long = "0.25 s", "#,
            r#"ratio = { on = "15 dB", off = "6 dB" }, gap = "0.003 s", longest = "0.1 s", fft = 512 }, "#,
            r#"{ name = "Clicks", channel = 0, short = "0.00025 s", long = "0.5 s", "#,
            r#"level = { on = "-70 dB", off = "-76 dB" }, ratio = { on = "12 dB", off = "6 dB" }, gap = "0.005 s", "#,
            r#"longest = "1 s", fft = 256 }]  # default"#,
        )
        .to_owned(),
        "session.new_tape_offer_bytes = 4294967296  # default".to_owned(),
        "session.import_spill_bytes = 268435456  # default".to_owned(),
        r#"session.spill_bytes = "off"  # default"#.to_owned(),
        r#"session.spill_idle = "off"  # default"#.to_owned(),
        "session.memory_max = { share = 80 }  # default".to_owned(),
        r#"session.memory_full = "stop"  # default"#.to_owned(),
        "session.memory_warn = 300  # default".to_owned(),
        "session.added_max = 4294967296  # default".to_owned(),
        "session.open_max = 16  # default".to_owned(),
        "session.untitled_keep_days = 14  # default".to_owned(),
        "session.fold_from = 600  # default".to_owned(),
        "session.threads = 2  # default".to_owned(),
        "session.adc_read_every_ms = 100  # default".to_owned(),
        "calls.calls_max = 64  # default".to_owned(),
        "calls.follows_max = 32  # default".to_owned(),
        "calls.follow_queue_max = 1024  # default".to_owned(),
        "calls.slow_after = 1000  # default".to_owned(),
        "calls.poll_slow = 20  # default".to_owned(),
        "calls.tries_max = 4  # default".to_owned(),
        "calls.retry_wait = 250  # default".to_owned(),
        "calls.retry_wait_max = 5000  # default".to_owned(),
        "calls.slow_frame = { millis = 50 }  # default".to_owned(),
        r#"projects.similar_opens = "tab"  # default"#.to_owned(),
        r#"analysis.threads = "all"  # default"#.to_owned(),
        r#"analysis.spectrogram.save = "never"  # default"#.to_owned(),
        r#"analysis.spectrogram.added = "compute"  # default"#.to_owned(),
        r#"analysis.bursts.save = "always"  # default"#.to_owned(),
        r#"analysis.bursts.added = "compute"  # default"#.to_owned(),
        r#"analysis.rate.save = "always"  # default"#.to_owned(),
        r#"analysis.rate.added = "compute"  # default"#.to_owned(),
        r#"analysis.filter.save = "always"  # default"#.to_owned(),
        r#"analysis.filter.added = "compute"  # default"#.to_owned(),
        r#"analysis.heat_map.save = "always"  # default"#.to_owned(),
        r#"analysis.heat_map.added = "compute"  # default"#.to_owned(),
        r#"analysis.packets.save = "always"  # default"#.to_owned(),
        r#"analysis.packets.added = "compute"  # default"#.to_owned(),
        r#"analysis.burst_groups.save = "always"  # default"#.to_owned(),
        r#"analysis.burst_groups.added = "compute"  # default"#.to_owned(),
        r#"analysis.operator.save = "always"  # default"#.to_owned(),
        r#"analysis.operator.added = "compute"  # default"#.to_owned(),
        r#"analysis.script.save = "always"  # default"#.to_owned(),
        r#"analysis.script.added = "compute"  # default"#.to_owned(),
        r#"updates.mode = "download"  # default"#.to_owned(),
        r#"updates.channel = "stable"  # default"#.to_owned(),
        "updates.check_interval_hours = 24  # default".to_owned(),
        "updates.keep_releases = 3  # default".to_owned(),
        "updates.download_max = 536870912  # default".to_owned(),
        "updates.start_delay = 30  # default".to_owned(),
        "updates.connect_timeout = 10  # default".to_owned(),
        "updates.manifest_timeout = 30  # default".to_owned(),
        "updates.stall_timeout = 30  # default".to_owned(),
        "start.page = \"shipped\"  # default".to_owned(),
        "start.demo_loop = true  # default".to_owned(),
        "start.script_tour = false  # default".to_owned(),
        r#"timeline.spectrogram_levels = "120 dB"  # default"#.to_owned(),
        "timeline.fold_lanes = true  # default".to_owned(),
        "timeline.folded_height = 22  # default".to_owned(),
        "timeline.spotlight = true  # default".to_owned(),
        r#"timeline.spotlight_animation = "off"  # default"#.to_owned(),
        "timeline.torch_width = 24  # default".to_owned(),
        "timeline.card_update = 200  # default".to_owned(),
        "timeline.xy_samples_max = 8000000  # default".to_owned(),
        r#"timeline.marker_key = "M"  # default"#.to_owned(),
        "exports.groups = {}  # default".to_owned(),
        "exports.answer_max = 60  # default".to_owned(),
        "exports.path_programs = true  # default".to_owned(),
        r#"record.default_rate = "48000 Hz"  # default"#.to_owned(),
        r#"record.level_from = "-24 dB"  # default"#.to_owned(),
        r#"record.level_to = "-6 dB"  # default"#.to_owned(),
        r#"record.level_window = "30 s"  # default"#.to_owned(),
        r#"record.level_hold = "3 s"  # default"#.to_owned(),
        "data.ask_above = 10737418240  # default".to_owned(),
        "data.keep_free = 10737418240  # default".to_owned(),
        r#"data.paths_max = "off"  # default"#.to_owned(),
        "undo.step_over = []  # default".to_owned(),
        "live.memory = 33554432  # default".to_owned(),
        "video.frame_rate = 30  # default".to_owned(),
        "video.pointer = true  # default".to_owned(),
        "video.sound = true  # default".to_owned(),
        r#"video.card = ""  # default"#.to_owned(),
        r#"share.relay = "public"  # default"#.to_owned(),
        "share.life = { secs = 14400 }  # default".to_owned(),
        "share.keep = false  # default".to_owned(),
        "share.guests_max = 8  # default".to_owned(),
        "share.asking_max = 8  # default".to_owned(),
        "share.unproven_max = 16  # default".to_owned(),
        "share.proof_wait = 10  # default".to_owned(),
        "share.requests_max = 16  # default".to_owned(),
        "share.ranges_max = 1024  # default".to_owned(),
        "share.answer_max = 4194304  # default".to_owned(),
        r#"share.upload = "half"  # default"#.to_owned(),
        "share.name_max = 32  # default".to_owned(),
        "share.cache_max = 2147483648  # default".to_owned(),
        "share.show_cursors = true  # default".to_owned(),
        "share.send_cursor = true  # default".to_owned(),
        "log.fetch_firmware_files = false  # default".to_owned(),
    ];
    assert_eq!(out.lines().collect::<Vec<_>>(), expected, "{out}");
}

#[test]
fn config_show_takes_one_setting_and_json() {
    let scratch = Scratch::new();
    let ran = scratch.run(&["config", "show", "mcp.socket", "--json"], &[("SCOPEWRIGHT_MCP_SOCKET", "false")]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let json: serde_json::Value = serde_json::from_slice(&ran.stdout).expect("JSON");
    assert_eq!(json["mcp.socket"]["value"], false);
    assert_eq!(json["mcp.socket"]["origin"]["source"], "SCOPEWRIGHT_MCP_SOCKET");
    assert_eq!(json.as_object().map(serde_json::Map::len), Some(1), "only the one setting");
}

#[test]
fn config_show_refuses_a_setting_that_is_not_there() {
    let ran = Scratch::new().run(&["config", "show", "mcp.port"], &[]);
    assert_eq!(ran.status.code(), Some(2), "a mistake in the arguments");
    assert!(text(&ran.stderr).contains("there is no setting `mcp.port`"), "{}", text(&ran.stderr));
}

#[test]
fn config_flag_takes_the_place_of_the_project_file() {
    let scratch = Scratch::new();
    scratch.write_project("[mcp]\nbatch_max = 16\n");
    let other = scratch.home.path().join("bench.toml");
    std::fs::write(&other, "[mcp]\nbatch_max = 4\n").expect("written");
    let other = other.to_str().expect("a UTF-8 path");
    let ran = scratch.run(&["--config", other, "config", "show", "mcp.batch_max"], &[]);
    assert_eq!(text(&ran.stdout), "mcp.batch_max = 4\n", "{}", text(&ran.stderr));
    let missing = scratch.run(&["config", "show", "--config", "nowhere.toml"], &[]);
    assert_eq!(missing.status.code(), Some(78), "a file the person named has to be there");
}

#[test]
fn an_unknown_key_warns_in_config_show_and_fails_check() {
    let scratch = Scratch::new();
    scratch.write_user("[mcp]\nport = 4000\n");
    let shown = scratch.run(&["config", "show"], &[]);
    assert!(shown.status.success(), "a key of a newer version does not stop a read");
    assert!(text(&shown.stderr).contains("unknown key `mcp.port`"), "{}", text(&shown.stderr));
    let checked = scratch.run(&["check"], &[]);
    assert_eq!(checked.status.code(), Some(78), "check refuses it");
    let error = text(&checked.stderr);
    assert!(error.contains("unknown key `mcp.port`") && error.contains("1 to fix in the settings"), "{error}");
}

#[test]
fn a_bad_value_stops_config_show_and_check_passes_without_one() {
    let scratch = Scratch::new();
    scratch.write_project("[mcp]\nbatch_max = 0\n");
    let shown = scratch.run(&["config", "show"], &[]);
    assert_eq!(shown.status.code(), Some(78), "{}", text(&shown.stderr));
    assert!(text(&shown.stderr).contains("mcp.batch_max"), "{}", text(&shown.stderr));
    std::fs::remove_file(scratch.project.path().join("scopewright.toml")).expect("removed");
    let checked = scratch.run(&["check"], &[]);
    assert!(checked.status.success(), "{}", text(&checked.stderr));
    assert_eq!(text(&checked.stdout), "the settings are fine\n");
}

#[test]
fn set_wins_over_the_files_and_the_environment() {
    let scratch = Scratch::new();
    scratch.write_user("[mcp]\nbatch_max = 8\n");
    let args = ["--set", "mcp.batch_max=32", "config", "show", "mcp.batch_max", "--origin"];
    let ran = scratch.run(&args, &[("SCOPEWRIGHT_MCP_BATCH_MAX", "16")]);
    assert_eq!(text(&ran.stdout), "mcp.batch_max = 32  # flag --set\n", "{}", text(&ran.stderr));
    let wrong = scratch.run(&["--set", "mcp.port=1", "check"], &[]);
    assert_eq!(wrong.status.code(), Some(78), "a key that is no setting");
    assert!(text(&wrong.stderr).contains("`mcp.port`"), "{}", text(&wrong.stderr));
}

#[test]
fn config_schema_has_the_doc_line_and_default_of_each_setting() {
    let ran = Scratch::new().run(&["config", "schema"], &[]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let schema: serde_json::Value = serde_json::from_slice(&ran.stdout).expect("JSON");
    let socket = &schema["properties"]["mcp"]["properties"]["socket"];
    assert_eq!(socket["default"], true);
    assert!(socket["description"].as_str().is_some_and(|d| d.contains("local socket")), "{socket}");
    let agents = &schema["properties"]["agents"];
    assert_eq!(agents["x-must-understand"], true, "used whole or not at all: {agents}");
    assert_eq!(agents["properties"]["read_anywhere"]["default"], true, "{agents}");
    assert_eq!(agents["properties"]["write_anywhere"]["default"], false, "{agents}");
}

#[test]
fn a_project_file_does_not_widen_where_agents_write() {
    let scratch = Scratch::new();
    scratch.write_project("[agents]\nwrite_anywhere = true\n");
    let ran = scratch.run(&["config", "show", "agents"], &[]);
    assert!(ran.status.success(), "{}", text(&ran.stderr));
    let out = text(&ran.stdout);
    assert!(out.contains("agents is held, none of it is used"), "{out}");
}

/// A scratch folder that holds the user's file.
struct Home(tempfile::TempDir);

impl Home {
    /// A home whose user file holds `text`; none when `text` is empty.
    fn with(text: &str) -> Self {
        let home = Self(tempfile::tempdir().expect("a scratch home"));
        if !text.is_empty() {
            std::fs::create_dir_all(home.file().parent().expect("a folder")).expect("the config folder");
            std::fs::write(home.file(), text).expect("the user file");
        }
        home
    }

    fn file(&self) -> PathBuf {
        self.0.path().join("scopewright").join("scopewright.toml")
    }

    fn text(&self) -> String {
        std::fs::read_to_string(self.file()).expect("the user file")
    }

    /// The settings of a window in this home, with the variables `env` and the flags `sets`.
    fn layered(&self, env: &[(&str, &str)], sets: &[(&str, &str)]) -> Layered {
        let tool = sw_settings::tool("0.0.0");
        let files = Files { user: Some(self.file()), ..Files::default() };
        let env: Vec<(String, OsString)> = env.iter().map(|(k, v)| ((*k).to_owned(), (*v).into())).collect();
        let var = |name: &str| env.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone());
        let sets = sets.iter().chain([&crate::ui::NO_DEMO]).map(|(k, v)| ((*k).to_owned(), (*v).to_owned())).collect();
        let sources = Sources::new(&tool, files, var, sets);
        Layered::load(tool, sources)
    }
}

/// The app on `layered`, its Settings window open at the Agents page over a page without a panel, so every control
/// found is a setting's.
fn agents_page(layered: Layered) -> egui_kittest::Harness<'static, crate::ui::Settled> {
    page(layered, "mcp")
}

/// As [`agents_page`], open at the page of `section`.
fn page(layered: Layered, section: &str) -> egui_kittest::Harness<'static, crate::ui::Settled> {
    let mut h = app_started(TestSession::new("roman", [1; 16]), layered);
    h.state_mut().app_mut().show_page(scopewright::pages::Page::Captures);
    h.state_mut().app_mut().open_settings(section);
    h.run_steps(4);
    h
}

/// Types `text` into the text field that shows `value`, in place of it, and presses Enter.
fn enter(h: &mut egui_kittest::Harness<'static, crate::ui::Settled>, value: &str, text: &str) {
    let field = || h.get_all_by_value(value).find(|n| n.accesskit_node().role() == Role::TextInput);
    field().expect("a text field").focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(1);
    let focused = h.get_all_by_role(Role::TextInput).find(|n| n.is_focused());
    focused.expect("the field has the focus").type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
}

#[test]
fn the_agents_switch_writes_the_user_file_and_keeps_its_comments() {
    let home = Home::with("# mine\n[mcp]\nsocket = false # off on this laptop\n");
    let mut h = agents_page(home.layered(&[], &[]));
    assert!(!h.state().app().settings().settings().mcp.socket, "the file turned it off");
    h.get_by_label("mcp.socket");
    crate::ui::setting_switch(&h).click();
    h.run_steps(4);
    assert!(h.state().app().settings().settings().mcp.socket, "on again");
    assert_eq!(home.text(), "# mine\n[mcp]\nsocket = true # off on this laptop\n");
}

#[test]
fn a_number_typed_on_the_page_is_saved_and_reset_takes_it_out() {
    let home = Home::with("");
    let mut h = agents_page(home.layered(&[], &[]));
    enter(&mut h, "256", "2560");
    h.run_steps(4);
    assert_eq!(h.state().app().settings().settings().mcp.batch_max.get(), 2560);
    assert_eq!(home.text(), "[mcp]\nbatch_max = 2560\n");
    h.get_by_label("Reset mcp.batch_max").click();
    h.run_steps(4);
    assert_eq!(h.state().app().settings().settings().mcp, McpSettings::default());
    assert!(!home.text().contains("batch_max"), "{}", home.text());
}

#[test]
fn the_fetch_of_firmware_files_is_turned_on_by_the_person() {
    let home = Home::with("");
    let mut h = page(home.layered(&[], &[]), "log");
    assert!(!h.state().app().settings().settings().fetches_firmware_files(), "off at first");
    h.get_by_label("log.fetch_firmware_files");
    crate::ui::setting_switch(&h).click();
    h.run_steps(4);
    assert!(h.state().app().settings().settings().fetches_firmware_files());
    assert_eq!(home.text(), "[log]\nfetch_firmware_files = true\n");
}

/// Stable in the file is a person's choice to leave nightly; no line at all is none.
#[test]
fn reset_of_the_update_channel_writes_stable() {
    let home = Home::with("[updates]\nchannel = \"nightly\"\n");
    let mut h = page(home.layered(&[], &[]), "updates");
    h.get_by_label("Reset updates.channel").click();
    h.run_steps(4);
    assert_eq!(home.text(), "[updates]\nchannel = \"stable\"\n");
}

/// The channel is one of three buttons, each saying on hover what it brings.
#[test]
fn the_update_channel_is_switched_by_a_click() {
    let home = Home::with("");
    let mut h = page(home.layered(&[], &[]), "updates");
    h.get_by_label("updates.channel: Nightly").hover();
    h.run_steps(30);
    h.get_by_label_contains("Only a build with the nightly key");
    for (button, channel) in [("Nightly", "nightly"), ("Beta", "beta"), ("Stable", "stable")] {
        h.get_by_label(&format!("updates.channel: {button}")).click();
        h.run_steps(4);
        assert_eq!(home.text(), format!("[updates]\nchannel = \"{channel}\"\n"));
    }
}

/// The Timeline page of the Settings window sets the levels spectrograms show (TL-304): the file holds the choice, and
/// the lane's menu names it.
#[test]
fn the_spectrogram_levels_set_on_the_timeline_page_reach_the_lanes() {
    let dir = tempfile::tempdir().expect("a scratch folder");
    let session = TestSession::new("roman", [1; 16]);
    crate::analysis::spectrogram(&session, dir.path());
    let home = Home::with("");
    let mut h = app_started(session, home.layered(&[], &[]));
    // tall enough for the whole lane menu
    h.set_size(egui::vec2(1100.0, 1500.0));
    h.state_mut().app_mut().open_settings("timeline");
    h.run_steps(4);
    // six choices have no room side by side: a menu named by its pick
    h.get_by_label("timeline.spectrogram_levels: 120 dB").click();
    h.run_steps(4);
    h.get_by_label("timeline.spectrogram_levels: 60 dB").click();
    h.run_steps(4);
    assert_eq!(home.text(), "[timeline]\nspectrogram_levels = \"60 dB\"\n");
    // the window covers the lanes: its own Close, the topmost one
    let close = h.get_all_by_label("Close").min_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    close.expect("the Settings window's").click();
    h.run_steps(4);
    let lowest = h.get_all_by_label("Lane settings").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    lowest.expect("the spectrogram's lane").click();
    crate::keep::until(&mut h, "the lane's menu shows the setting", |h| {
        h.query_by_label("Levels shown")
            .is_some_and(|bar| bar.accesskit_node().value().as_deref() == Some("60"))
    });
}

/// The Timeline page sets how high a folded lane is (TL-318): 16 to 32 points, anything else is refused and kept out of
/// the file.
#[test]
fn a_folded_lanes_height_set_on_the_timeline_page_stays_within_its_limits() {
    let home = Home::with("");
    let mut h = agents_page(home.layered(&[], &[]));
    h.state_mut().app_mut().open_settings("timeline");
    h.run_steps(4);
    enter(&mut h, "22", "28");
    h.run_steps(4);
    assert_eq!(h.state().app().settings().settings().timeline.folded_height.points(), 28);
    assert_eq!(home.text(), "[timeline]\nfolded_height = 28\n");
    enter(&mut h, "28", "90");
    h.run_steps(4);
    assert_eq!(home.text(), "[timeline]\nfolded_height = 28\n", "90 is refused");
}

/// The Timeline page sets the light on what the pointer is over (TL-365): on or off, its animation, its width and how
/// often the card's numbers change. A value past the limits is refused and kept out of the file.
#[test]
fn the_spotlight_is_set_on_the_timeline_page() {
    let home = Home::with("");
    let mut h = agents_page(home.layered(&[], &[]));
    h.state_mut().app_mut().open_settings("timeline");
    h.run_steps(4);
    h.hover_at(egui::pos2(470.0, 300.0));
    h.event(egui::Event::MouseWheel {
        source: egui::MouseWheelSource::Unknown,
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -2000.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(60);
    crate::picture::picture(&mut h, "settings_timeline");
    let refused = [("24", "7"), ("off", "0"), ("200", "20")];
    for (value, text) in refused {
        enter(&mut h, value, text);
        h.run_steps(4);
        assert!(!home.file().exists(), "{text} is refused in place of {value}: nothing is written");
    }
    // a refused text stays in its field
    for (value, text) in [("7", "40"), ("0", "150"), ("20", "250")] {
        enter(&mut h, value, text);
        h.run_steps(4);
    }
    let set = h.state().app().settings().settings().timeline;
    assert_eq!(set.torch_width.points(), 40);
    assert_eq!(set.spotlight_animation.millis().map(|t| t.get()), Some(150));
    assert_eq!(set.card_update.millis().get(), 250);
    assert_eq!(home.text(), "[timeline]\ntorch_width = 40\nspotlight_animation = 150\ncard_update = 250\n");
    enter(&mut h, "150", "off");
    h.run_steps(4);
    assert_eq!(h.state().app().settings().settings().timeline.spotlight_animation.millis(), None);
}

#[test]
fn a_value_the_setting_does_not_take_is_a_warning_and_nothing_is_written() {
    let home = Home::with("[mcp]\nbatch_max = 77\n");
    let mut h = agents_page(home.layered(&[], &[]));
    enter(&mut h, "77", "x");
    h.run_steps(4);
    h.get_by_label_contains("The setting was not saved");
    assert_eq!(home.text(), "[mcp]\nbatch_max = 77\n", "the file stays as it was");
}

#[test]
fn a_setting_a_later_layer_decides_is_shown_with_why_it_cannot_change_here() {
    let home = Home::with("");
    let h = agents_page(home.layered(&[("SCOPEWRIGHT_MCP_SOCKET", "false")], &[("mcp.batch_max", "4")]));
    assert!(crate::ui::setting_switch(&h).accesskit_node().is_disabled(), "the variable decides it");
    h.get_by_label_contains("Comes from the environment SCOPEWRIGHT_MCP_SOCKET");
    h.get_by_label_contains("Comes from the flag --set");
    assert_eq!(h.state().app().settings().settings().mcp.batch_max.get(), 4);
}

#[test]
fn a_bad_value_at_the_start_is_a_warning_and_the_default_stays() {
    let home = Home::with("[mcp]\nbatch_max = 0\n");
    let layered = home.layered(&[], &[]);
    let quiet = Settings {
        start: StartSettings { page: StartPlays::Plain, ..StartSettings::default() },
        ..Settings::default()
    };
    assert_eq!(*layered.settings(), quiet, "the bad value is left out; the demo loop is off in every app test");
    let mut h = app_started(TestSession::new("roman", [1; 16]), layered);
    h.run_steps(4);
    h.get_by_label_contains(&format!("Settings: {}:2: `mcp.batch_max`", home.file().display()));
}

/// A user file with two bursts presets, the first with a time in volts.
const ONE_BAD_TIME: &str = "[mcp]\nbatch_max = 8\n\
    [[bursts.presets]]\nname = \"Relay\"\nchannel = 0\nshort = \"0.0003 V\"\nlong = \"0.75 s\"\n\
    ratio = { on = \"9 dB\", off = \"3 dB\" }\ngap = \"0.004 s\"\nlongest = \"0.2 s\"\nfft = 1024\n\
    [[bursts.presets]]\nname = \"Knock\"\nchannel = 0\nshort = \"0.001 s\"\nlong = \"1 s\"\n\
    ratio = { on = \"9 dB\", off = \"3 dB\" }\ngap = \"0.004 s\"\nlongest = \"0.2 s\"\nfft = 1024\n";

#[test]
fn a_bad_value_of_a_preset_is_a_warning_and_the_file_keeps_the_rest() {
    let home = Home::with(ONE_BAD_TIME);
    let layered = home.layered(&[], &[]);
    let settings = layered.settings();
    assert_eq!(settings.mcp.batch_max.get(), 8);
    let presets: Vec<_> = settings.bursts.presets.iter().map(|p| (p.name.as_str(), p.short.get(), p.long.get())).collect();
    assert_eq!(
        presets,
        [("Relay", 250, 750_000), ("Knock", 1_000, 1_000_000)],
        "the default for the bad time alone"
    );
    let mut h = app_started(TestSession::new("roman", [1; 16]), layered);
    h.run_steps(4);
    h.get_by_label_contains("Settings: `bursts.presets.0.short`");
}

#[test]
fn a_bad_value_of_a_preset_stops_config_show_and_check() {
    let scratch = Scratch::new();
    scratch.write_user(ONE_BAD_TIME);
    for args in [&["config", "show"][..], &["check"][..]] {
        let ran = scratch.run(args, &[]);
        assert_eq!(ran.status.code(), Some(78), "{args:?}: {}", text(&ran.stderr));
        assert!(text(&ran.stderr).contains("`bursts.presets.0.short`"), "{args:?}: {}", text(&ran.stderr));
    }
    scratch.write_project("[bursts]\npresets = []\n");
    let shown = scratch.run(&["config", "show", "bursts.presets"], &[]);
    assert_eq!(text(&shown.stdout), "bursts.presets = []\n", "a later layer replaces it: {}", text(&shown.stderr));
    let checked = scratch.run(&["check"], &[]);
    assert_eq!(checked.status.code(), Some(78), "check finds it still");
}

/// The Settings window has a 3D mouse page (TL-247); an app started for a test has no client, and the page says so.
#[test]
fn the_3d_mouse_page_says_when_the_app_has_no_client() {
    let mut h = app_started(TestSession::new("roman", [1; 16]), Home::with("").layered(&[], &[]));
    h.state_mut().app_mut().open_settings("spacemouse");
    h.run_steps(4);
    h.get_by_label_contains("No 3D mouse in this run");
}

/// In a browser the Drawing page picks what the next start draws with (PLAT-6): a choice the page keeps shows as
/// picked, and one it does not keep says why.
#[test]
fn the_drawing_page_keeps_a_renderer_for_the_next_start() {
    use std::sync::{Arc, Mutex};
    use ve_gpu::web::Choice;
    let kept = Arc::new(Mutex::new(Vec::new()));
    let keeps = Arc::clone(&kept);
    let keep = move |choice| {
        keeps.lock().expect("no test panicked with it").push(choice);
        if choice == Choice::WebGpu {
            Err("the browser is full".to_owned())
        } else {
            Ok(())
        }
    };
    let mut h = app_started(TestSession::new("roman", [1; 16]), Home::with("").layered(&[], &[]));
    let drawing = scopewright::Drawing {
        in_use: "WebGL2",
        setting: Choice::Auto,
        forced: None,
        refused: Vec::new(),
        keep: Box::new(keep),
    };
    let ctx = h.ctx.clone();
    h.state().app().show_drawing(&ctx, drawing);
    h.state_mut().app_mut().open_settings("drawing");
    h.run_steps(4);
    h.get_by_label_contains("Draws with WebGL2 now");
    h.get_by_role_and_label(Role::RadioButton, "WebGPU").click();
    h.run_steps(4);
    h.get_by_label_contains("the browser is full");
    h.get_by_role_and_label(Role::RadioButton, "WebGL2").click();
    h.run_steps(4);
    assert_eq!(*kept.lock().expect("no test panicked with it"), [Choice::WebGpu, Choice::WebGl]);
    assert!(h.query_by_label_contains("the browser is full").is_none(), "kept now");
}

/// The page Editing says what undo steps over (DATA-12): a switch writes the person's file, and off again takes it out.
#[test]
fn the_editing_page_sets_what_undo_steps_over() {
    let home = Home::with("");
    let mut h = app_started(TestSession::new("roman", [1; 16]), home.layered(&[], &[]));
    h.state_mut().app_mut().show_page(scopewright::pages::Page::Captures);
    h.state_mut().app_mut().open_settings("undo");
    h.run_steps(4);
    assert_eq!(crate::ui::setting_switches(&h).count(), 5, "one for each kind");
    crate::ui::setting_switch(&h).click();
    h.run_steps(4);
    assert_eq!(h.state().app().settings().settings().undo.step_over, [sw_settings::EditKind::Settings]);
    assert_eq!(home.text(), "[undo]\nstep_over = [\"settings\"]\n");
    crate::ui::setting_switch(&h).click();
    h.run_steps(4);
    assert!(h.state().app().settings().settings().undo.step_over.is_empty());
    assert!(!home.text().contains("step_over"), "{}", home.text());
}
