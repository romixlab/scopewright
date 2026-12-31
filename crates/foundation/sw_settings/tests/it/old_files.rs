//! Settings files of older versions still read: every value as it was, and one that cannot be read costs no other
//! (PLAT-18).
//!
//! The files in `old_files/` are made up from the types of their version. All of a version's settings are in its file.

use exact_units::{Count, Days, Hours, Micros, Millis, Percent, Secs};
use std::num::{NonZeroU8, NonZeroUsize};
use sw_settings::{
    AddedRun, AgentsSettings, AnalysisKind, AnalysisSettings, BurstsPreset, BurstsSettings, Bytes, CallsSettings, CardUpdate,
    ConfirmScript, DataAsks, Db, ExportsSettings, FoldedHeight, McpSettings, MemoryFull, MemoryMax, ProjectsSettings, RecordRate,
    RecordSettings, SaveData, ScriptEnd, ScriptsSettings, SessionSettings, Settings, SimilarOpens, SlowFrame, SpectrogramLevels,
    SpillBytes, SpillIdle, StartPlays, StartSettings, Thresholds, TorchWidth, UpdatesChannel, UpdatesMode, UpdatesSettings, XySamplesMax,
    tool,
};
use vc_settings::{Layer, Loaded, MustUnderstand, ProblemKind};

const OF_0_35_0: &str = include_str!("old_files/0.35.0.toml");
const OF_0_36_1: &str = include_str!("old_files/0.36.1.toml");
const OF_0_37_0_BETA_2: &str = include_str!("old_files/0.37.0-beta.2.toml");

/// The settings of the person's file `text`, read as the window reads them.
fn read(text: &str) -> Loaded<Settings> {
    tool("0.0.0").layers().text(Layer::User, "/u/scopewright.toml", text).resolve()
}

fn size(at_least_one: usize) -> NonZeroUsize {
    NonZeroUsize::new(at_least_one).expect("not zero")
}

/// The two presets of each file.
fn presets() -> Vec<BurstsPreset> {
    let relay = BurstsPreset {
        name: "Relay".to_owned(),
        channel: 1,
        short: Micros::new(333),
        long: Micros::new(750_000),
        level: Some(Thresholds { on: Db::new(-525), off: Db::new(-600) }),
        ratio: Some(Thresholds { on: Db::new(91), off: Db::new(0) }),
        gap: Micros::new(4_001),
        longest: Micros::new(200_000),
        fft: Count::new(1024),
        unread: Vec::new(),
    };
    let knock = BurstsPreset {
        name: "Knock".to_owned(),
        channel: 0,
        short: Micros::new(1_000),
        long: Micros::new(2_000_000),
        level: None,
        ratio: Some(Thresholds { on: Db::new(180), off: Db::new(-5) }),
        gap: Micros::new(20_000),
        longest: Micros::new(u32::MAX),
        fft: Count::new(64),
        unread: Vec::new(),
    };
    vec![relay, knock]
}

/// What the file of 0.35.0 says; the settings it does not have are the defaults.
fn of_0_35_0() -> Settings {
    let mut settings = Settings {
        mcp: McpSettings {
            socket: false,
            list_page_max: size(250),
            batch_max: size(32),
            reply_max: Bytes::new(128 << 10),
            ..McpSettings::default()
        },
        agents: MustUnderstand::Understood(AgentsSettings {
            read_anywhere: false,
            write_anywhere: true,
            data_asks: DataAsks::NONE,
        }),
        bursts: BurstsSettings { presets: presets() },
        session: session(),
        calls: calls(),
        projects: ProjectsSettings { similar_opens: SimilarOpens::Compare },
        analysis: analysis(),
        updates: updates(),
        start: StartSettings { demo_loop: false, ..StartSettings::default() },
        ..Settings::default()
    };
    settings.timeline.spectrogram_levels = SpectrogramLevels::Db80;
    settings.timeline.fold_lanes = false;
    settings.timeline.folded_height = FoldedHeight::try_from(28).expect("a height it takes");
    settings
}

fn session() -> SessionSettings {
    SessionSettings {
        new_tape_offer_bytes: Bytes::new(1 << 30),
        import_spill_bytes: Bytes::new(64 << 20),
        spill_bytes: SpillBytes::Bytes(Bytes::new(512 << 20)),
        spill_idle: SpillIdle::Secs(Secs::new(90)),
        memory_max: MemoryMax::Share(Percent::new(50)),
        memory_full: MemoryFull::DropOldest,
        memory_warn: Secs::new(120),
        open_max: size(4),
        untitled_keep: Days::new(30),
        fold_from: Secs::new(60),
        threads: size(3),
        ..SessionSettings::default()
    }
}

fn calls() -> CallsSettings {
    CallsSettings {
        calls_max: 16,
        follows_max: 8,
        follow_queue_max: 256,
        slow_after: Millis::new(2_000),
        poll_slow: Millis::new(40),
        tries_max: NonZeroU8::new(2).expect("not zero"),
        retry_wait: Millis::new(100),
        retry_wait_max: Millis::new(1_000),
        slow_frame: SlowFrame::Millis(Millis::new(120)),
    }
}

/// The results of the analysis scripts came after 0.36.1.
fn analysis() -> AnalysisSettings {
    let never = AnalysisKind { save: SaveData::Never, added: AddedRun::Wait };
    AnalysisSettings {
        spectrogram: AnalysisKind { save: SaveData::Always, ..never },
        bursts: never,
        rate: AnalysisKind { save: SaveData::Under(Bytes::new(1 << 20)), ..never },
        filter: never,
        heat_map: never,
        operator: never,
        ..AnalysisSettings::default()
    }
}

fn updates() -> UpdatesSettings {
    UpdatesSettings {
        mode: UpdatesMode::Notify,
        channel: UpdatesChannel::Beta,
        check_interval: Hours::new(12),
        keep_releases: size(5),
        download_max: Bytes::new(256 << 20),
        start_delay: Secs::new(60),
        connect_timeout: Secs::new(5),
        manifest_timeout: Secs::new(15),
        stall_timeout: Secs::new(20),
    }
}

/// What the file of 0.36.1 says, but for how it has exports written.
fn of_0_36_1() -> Settings {
    let mut settings = of_0_35_0();
    settings.mcp.greet = false;
    settings.mcp.remote_port = 47_300;
    settings.scripts = MustUnderstand::Understood(ScriptsSettings { confirm: ConfirmScript::EachRisky, at_end: ScriptEnd::PutBack });
    settings.session.adc_read_every = Millis::new(20);
    settings.timeline.spotlight = false;
    settings.timeline.spotlight_animation = serde_json::from_value(serde_json::json!(150)).expect("a time it takes");
    settings.timeline.torch_width = TorchWidth::try_from(40).expect("a width it takes");
    settings.timeline.card_update = CardUpdate::try_from(250).expect("a time it takes");
    settings.record = record();
    settings
}

fn record() -> RecordSettings {
    RecordSettings {
        default_rate: RecordRate::new(96_000),
        level_from: Db::new(-305),
        level_to: Db::new(-30),
        level_window: Secs::new(10),
        level_hold: Millis::new(1_500),
    }
}

fn of_0_37_0_beta_2() -> Settings {
    let mut settings = of_0_36_1();
    settings.session.added_max = Bytes::new(2 << 30);
    settings.analysis.script = AnalysisKind { save: SaveData::Never, added: AddedRun::Wait };
    settings.timeline.xy_samples_max = XySamplesMax::try_from(1_000_000).expect("a number it takes");
    settings.exports = ExportsSettings {
        groups: [("eventfull.csv".to_owned(), serde_json::json!({ "separator": "semicolon" }))].into(),
        answer_max: Secs::new(30),
        ..ExportsSettings::default()
    };
    settings
}

#[test]
fn a_file_of_0_35_0_reads_as_it_was() {
    let loaded = read(OF_0_35_0);
    assert_eq!(loaded.problems, []);
    assert_eq!(loaded.settings, of_0_35_0());
    assert_eq!(loaded.settings.start.plays(), StartPlays::Plain, "its switch still turns the demo off");
}

/// 0.37 moved the settings of exports into `exports.groups`: the older keys are named, and the rest reads.
#[test]
fn a_file_of_0_36_1_reads_as_it_was_but_for_exports() {
    let loaded = read(OF_0_36_1);
    let mut named: Vec<&str> = loaded.problems.iter().map(|problem| problem.key.as_str()).collect();
    named.sort_unstable();
    let moved = ["decimal", "digits", "line_end", "provenance", "separator", "time", "units"];
    assert_eq!(named, moved.map(|key| format!("exports.{key}")));
    assert!(
        loaded.problems.iter().all(|problem| problem.kind == ProblemKind::UnknownKey),
        "{:?}",
        loaded.problems
    );
    assert_eq!(loaded.settings, of_0_36_1());
    let animation = loaded.settings.timeline.spotlight_animation.millis();
    assert_eq!(animation.map(|time| time.get()), Some(150));
}

#[test]
fn a_file_of_0_37_0_beta_2_reads_as_it_was() {
    let loaded = read(OF_0_37_0_BETA_2);
    assert_eq!(loaded.problems, []);
    assert_eq!(loaded.settings, of_0_37_0_beta_2());
}

/// The file of 0.37.0-beta.2 with `bad` in place of `good`, which it has once.
fn with(good: &str, bad: &str) -> Loaded<Settings> {
    assert_eq!(OF_0_37_0_BETA_2.matches(good).count(), 1, "{good} stands in the file once");
    read(&OF_0_37_0_BETA_2.replace(good, bad))
}

/// A setting back at its default.
type Reset = fn(&mut Settings);

#[test]
fn a_setting_that_does_not_read_is_named_and_falls_back_alone() {
    let cases: [(&str, &str, &str, Reset); 7] = [
        ("record.default_rate", "\"96000 Hz\"", "\"96000 V\"", |s| {
            s.record.default_rate = RecordSettings::default().default_rate;
        }),
        ("record.level_from", "\"-30.5 dB\"", "\"-30.55 dB\"", |s| {
            s.record.level_from = RecordSettings::default().level_from;
        }),
        ("record.level_to", "\"-3 dB\"", "-3", |s| s.record.level_to = RecordSettings::default().level_to),
        ("record.level_window", "\"10 s\"", "\"ten\"", |s| {
            s.record.level_window = RecordSettings::default().level_window;
        }),
        ("record.level_hold", "\"1.5 s\"", "\"0.3333333 s\"", |s| {
            s.record.level_hold = RecordSettings::default().level_hold;
        }),
        ("calls.poll_slow", "poll_slow = 40", "poll_slow = \"40\"", |s| {
            s.calls.poll_slow = CallsSettings::default().poll_slow;
        }),
        ("timeline.folded_height", "folded_height = 28", "folded_height = 90", |s| {
            s.timeline.folded_height = FoldedHeight::default();
        }),
    ];
    for (key, good, bad, reset) in cases {
        let loaded = with(good, bad);
        let named: Vec<&str> = loaded.problems.iter().map(|problem| problem.key.as_str()).collect();
        assert_eq!(named, [key], "{:?}", loaded.problems);
        let mut rest = of_0_37_0_beta_2();
        reset(&mut rest);
        assert_eq!(loaded.settings, rest, "{key} alone");
    }
}

/// A preset's value back at the one of the preset "Clicks".
type ResetPreset = fn(&mut BurstsPreset);

#[test]
fn a_value_of_a_preset_that_does_not_read_is_named_and_falls_back_alone() {
    let cases: [(&str, &str, &str, ResetPreset); 9] = [
        ("name", "name = \"Relay\"", "name = 5", |p| p.name = "Unnamed".to_owned()),
        ("channel", "channel = 1", "channel = -1", |p| p.channel = 0),
        ("short", "\"0.000333 s\"", "\"0.0003333 s\"", |p| p.short = Micros::new(250)),
        ("long", "\"0.75 s\"", "\"0.75 V\"", |p| p.long = Micros::new(500_000)),
        ("gap", "gap = \"0.004001 s\"\n", "", |p| p.gap = Micros::new(5_000)),
        ("longest", "\"0.2 s\"", "\"5000 s\"", |p| p.longest = Micros::new(1_000_000)),
        ("fft", "fft = 1024", "fft = \"many\"", |p| p.fft = Count::new(256)),
        ("level.on", "\"-52.5 dB\"", "\"-52.55 dB\"", |p| {
            p.level = Some(Thresholds { on: Db::new(-700), off: Db::new(-600) });
        }),
        ("ratio.off", "\"0 dB\"", "\"none\"", |p| {
            p.ratio = Some(Thresholds { on: Db::new(91), off: Db::new(60) });
        }),
    ];
    for (key, good, bad, reset) in cases {
        let mut loaded = with(good, bad);
        assert_eq!(loaded.problems, [], "the list itself reads");
        let named: Vec<String> = loaded.settings.bursts.unread().map(|unread| unread.key).collect();
        assert_eq!(named, [format!("bursts.presets.0.{key}")]);
        loaded.settings.bursts.presets[0].unread.clear();
        let mut rest = of_0_37_0_beta_2();
        reset(&mut rest.bursts.presets[0]);
        assert_eq!(loaded.settings, rest, "{key} alone");
    }
}

/// Every value these settings hold is a decimal that ends, so no version wrote one rounded, and none is written after a
/// "≈". A setting in steps that are no such decimal fails here: its older files would hold rounded text.
#[test]
fn every_value_with_a_unit_is_written_exactly_and_reads_back() {
    let times = [0, 1, 7, 333_333, 1_000_001, u32::MAX];
    let levels = [i16::MIN, -701, -1, 0, 1, i16::MAX];
    for (time, level) in times.into_iter().zip(levels) {
        let record = RecordSettings {
            default_rate: RecordRate::new(time),
            level_from: Db::new(level),
            level_to: Db::new(level),
            level_window: Secs::new(time),
            level_hold: Millis::new(time),
        };
        let both = Some(Thresholds { on: Db::new(level), off: Db::new(level) });
        let time = Micros::new(time);
        let mut preset = presets().remove(0);
        (preset.short, preset.long, preset.gap, preset.longest) = (time, time, time, time);
        (preset.level, preset.ratio) = (both, both);

        let written = serde_json::to_string(&(&record, &preset)).expect("it is written");
        assert!(!written.contains('≈'), "{written}");
        let read: (RecordSettings, BurstsPreset) = serde_json::from_str(&written).expect("it reads back");
        assert_eq!(read, (record, preset), "{written}");
    }
}
