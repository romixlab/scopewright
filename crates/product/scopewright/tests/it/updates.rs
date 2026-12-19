//! The update bar in the bottom bar (PLAT-48): each state through a fake source, also a snapshot; Restart asks first
//! while a capture records; a restart under a watching launcher; "Updated to" after a restart into another release;
//! the `updates` commands over the same source; and the updater with and without the build's release keys.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use minisign::{KeyAlgorithm, KeyPair};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_api::sw_updates_api::{CheckStateOwned, Updates as _, UpdatesError};
use sw_fake_device::FakePortwright;
use sw_settings::UpdatesSettings;
use ve_release::layout::{Layout, ReleaseInfo, Source};
use ve_self_update::SelfManaged;
use ve_update::{CHECK, DOWNLOAD, RESTART, Relaunch, Release, Releases, Running, SWITCH, Tone, UpdateState, View};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use wire_weaver::prelude::MaxLen;

use scopewright::App;
use scopewright::session::Session;
use scopewright::updates::{RECORDING, UpdateSource, Updates};

use crate::ui::MemStorage;

/// The clock every age here counts to, in seconds since 1970.
const NOW: i64 = 1_800_000_000;
/// An hour, in seconds.
const HOUR: i64 = 3600;
/// What a restart starts.
const PROGRAM: &str = "/home/user/.local/share/scopewright/current/scopewright";
/// The bar's strip: wide enough for its widest state, one line high.
const STRIP: egui::Vec2 = vec2(760.0, 40.0);
/// Room below the strip for the menu of kept releases.
const WITH_MENU: egui::Vec2 = vec2(760.0, 300.0);
/// How long a test waits for the updater's thread before it fails: far beyond any step, never part of an outcome.
const PATIENCE: Duration = Duration::from_secs(60);
/// Why a build without release keys checks nothing, in the updater's words.
const NO_KEYS: &str = "This build carries no release keys, so it cannot check for updates.";

/// An updater as the bar sees it: a view the test sets, and the calls it was given.
#[derive(Default)]
struct Fake {
    view: Mutex<Arc<View>>,
    checks: AtomicUsize,
    downloads: AtomicUsize,
    marks: AtomicUsize,
    switched: Mutex<Vec<String>>,
    settings: Mutex<Vec<UpdatesSettings>>,
}

impl Fake {
    fn new(view: View) -> Arc<Self> {
        Arc::new(Self { view: Mutex::new(Arc::new(view)), ..Self::default() })
    }

    fn set(&self, view: View) {
        *self.view.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(view);
    }
}

impl Releases for Fake {
    fn view(&self) -> Arc<View> {
        self.view.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn switch(&self, id: &str) {
        self.switched.lock().unwrap_or_else(PoisonError::into_inner).push(id.to_owned());
    }

    fn program(&self) -> Result<PathBuf, String> {
        Ok(PathBuf::from(PROGRAM))
    }

    fn check(&self) {
        self.checks.fetch_add(1, Ordering::Relaxed);
    }

    fn download(&self) {
        self.downloads.fetch_add(1, Ordering::Relaxed);
    }
}

impl UpdateSource for Fake {
    fn mark_good(&self) {
        self.marks.fetch_add(1, Ordering::Relaxed);
    }

    fn set_settings(&self, settings: &UpdatesSettings) {
        self.settings.lock().unwrap_or_else(PoisonError::into_inner).push(*settings);
    }
}

fn release(id: &str, version: &str, commit: &str, age_h: i64) -> Release {
    Release {
        id: id.to_owned(),
        version: version.to_owned(),
        commit: Some(commit.to_owned()),
        build: None,
        installed_unix: Some(NOW - age_h * HOUR),
        note: Some("proved itself here".to_owned()),
        tone: Tone::Good,
        switch: Ok(()),
    }
}

/// Two kept releases, `c` the newer.
fn kept() -> Vec<Release> {
    let mut c = release("c", "0.4.2", "a1b2c3d", 2);
    c.note = None;
    c.tone = Tone::Neutral;
    vec![c, release("b", "0.4.1", "9f8e7d6", 26)]
}

/// The update check in `state`, checked an hour ago at a person's ask.
fn checked(state: UpdateState) -> ve_update::Updates {
    ve_update::Updates {
        state,
        last_checked_unix: Some(NOW - 60),
        newest_seen: Some("0.4.2".to_owned()),
        check: Ok(()),
        about: "Checks the stable channel at start and every 24 h; downloads a newer release.".to_owned(),
    }
}

/// A kept release `running` runs, `installed` is installed, the check in `state`.
fn managed(running: &str, installed: &str, state: UpdateState) -> View {
    View {
        running: Running::Release(running.to_owned()),
        installed: Some(installed.to_owned()),
        releases: kept(),
        working: None,
        problem: None,
        updates: Some(checked(state)),
    }
}

/// A build that does not update itself, such as a dev build or a distribution's package: `what` runs.
fn unmanaged(what: &str) -> View {
    View {
        running: Running::Other(what.to_owned()),
        installed: None,
        releases: Vec::new(),
        working: None,
        problem: None,
        updates: None,
    }
}

/// Mounts `pw0` and records its UART receiver into `session`, and leaves it recording.
fn recording(session: &Session) {
    session.commands().mount("pw0", Arc::new(FakePortwright::new())).expect("pw0 is a role");
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new("uart[0].rx".to_owned()).expect("short"),
    };
    let spec = RecordSpecOwned {
        sources: Some(MaxLen::new(vec![source]).expect("one source")),
        onto: RecordOntoOwned::Gathering,
    };
    block_on(session.served().capture().record(&CallContext::local(), spec)).expect("the receiver records");
}

/// The bar alone in a window of `size` over `fake`, Restart asking first while `session` records.
fn bar(fake: &Arc<Fake>, session: &Session, relaunch: &Relaunch, size: egui::Vec2) -> Harness<'static, Updates> {
    let updates = Updates::new(fake.clone(), UpdatesSettings::default(), relaunch.clone(), session.commands().clone());
    let mut h = Harness::builder()
        .with_size(size)
        .wgpu()
        .build_ui_state(|ui, u: &mut Updates| u.ui(ui), updates.now_unix(NOW));
    ve_theme::setup(&h.ctx);
    h.run_steps(4);
    h
}

/// Snapshots the bar over `view` as `name`.
fn snapshot(view: View, name: &str) -> Harness<'static, Updates> {
    let session = Session::new("roman", [1; 16]);
    let mut h = bar(&Fake::new(view), &session, &Relaunch::new(), STRIP);
    h.snapshot_options(name, &sw_ui_testkit::snapshot_options());
    h
}

#[test]
fn a_development_build_shows_its_version_only() {
    let h = snapshot(unmanaged("0.4.2 (a1b2c3d), a development build"), "update_bar_development");
    h.get_by_label("0.4.2 (a1b2c3d), a development build");
    assert!(h.query_by_label(RESTART).is_none());
}

#[test]
fn a_package_shows_its_version_only() {
    let h = snapshot(unmanaged("0.4.2, updated by the distribution's packages"), "update_bar_packaged");
    h.get_by_label("0.4.2, updated by the distribution's packages");
    assert!(h.query_by_label(RESTART).is_none());
}

#[test]
fn the_running_release_is_current() {
    let h = snapshot(managed("c", "c", UpdateState::Idle), "update_bar_current");
    h.get_by_label("0.4.2 (a1b2c3d)");
    assert!(h.query_by_label(RESTART).is_none());
}

#[test]
fn a_check_a_person_asked_for_shows_while_it_runs() {
    let h = snapshot(managed("c", "c", UpdateState::Checking { manual: true }), "update_bar_checking");
    h.get_by_label("Checking for updates");
}

#[test]
fn a_check_a_person_asked_for_says_up_to_date_for_a_moment() {
    let mut view = managed("c", "c", UpdateState::UpToDate { manual: true });
    if let Some(updates) = view.updates.as_mut() {
        updates.last_checked_unix = Some(NOW - 3);
    }
    let h = snapshot(view, "update_bar_up_to_date");
    h.get_by_label("Up to date");
}

#[test]
fn a_newer_release_downloads_on_a_click() {
    let available = UpdateState::Available { version: "0.4.3".to_owned(), size: 24 << 20 };
    let fake = Fake::new(managed("c", "c", available));
    let session = Session::new("roman", [1; 16]);
    let mut h = bar(&fake, &session, &Relaunch::new(), STRIP);
    h.snapshot_options("update_bar_available", &sw_ui_testkit::snapshot_options());
    h.get_by_label(DOWNLOAD).click();
    h.run_steps(2);
    assert_eq!(fake.downloads.load(Ordering::Relaxed), 1);
}

#[test]
fn a_download_shows_how_far() {
    let downloading = UpdateState::Downloading { version: "0.4.3".to_owned(), done: 9 << 20, total: 24 << 20 };
    let h = snapshot(managed("c", "c", downloading), "update_bar_downloading");
    h.get_by_label("Downloading 0.4.3");
    h.get_by_label("37%");
}

#[test]
fn a_download_is_verified_before_it_installs() {
    let h = snapshot(managed("c", "c", UpdateState::Verifying { version: "0.4.3".to_owned() }), "update_bar_verifying");
    h.get_by_label("Verifying 0.4.3");
}

#[test]
fn a_failed_update_says_why() {
    let failed = UpdateState::Failed { reason: "the server did not answer in 30 s".to_owned() };
    let h = snapshot(managed("c", "c", failed), "update_bar_failed");
    h.get_by_label("Update failed: the server did not answer in 30 s");
}

#[test]
fn a_newer_installed_release_restarts_on_a_click() {
    let fake = Fake::new(managed("b", "c", UpdateState::Idle));
    let (session, relaunch) = (Session::new("roman", [1; 16]), Relaunch::new());
    let mut h = bar(&fake, &session, &relaunch, STRIP);
    h.snapshot_options("update_bar_restart", &sw_ui_testkit::snapshot_options());
    h.get_by_label_contains("New version installed: 0.4.2 (a1b2c3d)");
    h.get_by_label(RESTART).click();
    h.run_steps(2);
    let planned = relaunch.planned().expect("a restart planned");
    assert_eq!(planned.program, PathBuf::from(PROGRAM));
}

#[test]
fn under_a_watching_launcher_restart_exits_for_it_and_leaves_the_placement() {
    let launched = |watcher| ve_launch::Launched {
        root: PathBuf::from("/home/user/.local/share/scopewright"),
        release: ve_launch::ReleaseId::new("0.4.2-a1b2c3d").expect("a release id"),
        on_trial: false,
        launcher: PathBuf::from(PROGRAM),
        watcher,
    };
    let (ctx, dir) = (egui::Context::default(), tempfile::tempdir().expect("a scratch folder"));
    let store = ve_update::PlacementStore::in_dir(dir.path());
    let watched = scopewright::updates::relaunch(Some(&launched(Some(4242))));
    assert_eq!(
        watched.finish(&store).expect("nothing planned"),
        std::process::ExitCode::SUCCESS,
        "no restart asked"
    );
    assert!(watched.request(&ctx, PathBuf::from(PROGRAM)));
    let code = watched.finish(&store).expect("the placement kept");
    assert_eq!(code, std::process::ExitCode::from(ve_launch::RESTART_CODE), "asks the launcher for a restart");
    assert!(store.take_restarted(Some(4242)).is_some(), "the placement waits under the launcher's pid");
    let unwatched = scopewright::updates::relaunch(Some(&launched(None)));
    assert!(unwatched.request(&ctx, PathBuf::from(PROGRAM)));
    assert_eq!(unwatched.planned().map(|p| p.program.clone()), Some(PathBuf::from(PROGRAM)), "starts the launcher");
}

#[test]
fn restart_asks_first_while_a_capture_records() {
    let fake = Fake::new(managed("b", "c", UpdateState::Idle));
    let (session, relaunch) = (Session::new("roman", [1; 16]), Relaunch::new());
    recording(&session);
    let mut h = bar(&fake, &session, &relaunch, vec2(760.0, 72.0));
    h.get_by_label(RESTART).click();
    h.run_steps(2);
    h.snapshot_options("update_bar_confirm_recording", &sw_ui_testkit::snapshot_options());
    h.get_by_label(&format!("{RECORDING} Restart anyway?"));
    assert!(relaunch.planned().is_none(), "nothing restarts before the answer");
    h.get_by_label("Keep running").click();
    h.run_steps(2);
    assert!(relaunch.planned().is_none(), "kept running");
    h.get_by_label(RESTART).click();
    h.run_steps(2);
    h.get_by_label("Restart anyway").click();
    h.run_steps(2);
    assert!(relaunch.planned().is_some(), "restarted on the second answer");
}

#[test]
fn the_menu_checks_and_switches_to_a_kept_release() {
    let fake = Fake::new(managed("c", "c", UpdateState::Idle));
    let session = Session::new("roman", [1; 16]);
    let mut h = bar(&fake, &session, &Relaunch::new(), WITH_MENU);
    h.get_by_label("0.4.2 (a1b2c3d)").click();
    h.run_steps(2);
    h.get_by_label(CHECK).click();
    h.run_steps(2);
    assert_eq!(fake.checks.load(Ordering::Relaxed), 1);
    h.get_by_label("0.4.2 (a1b2c3d)").click();
    h.run_steps(2);
    // Newest first: the running release's Switch is disabled, the older one's switches.
    h.get_all_by_label(SWITCH).last().expect("a Switch per kept release").click();
    h.run_steps(2);
    assert_eq!(*fake.switched.lock().unwrap_or_else(PoisonError::into_inner), ["b"]);
}

#[test]
fn a_build_without_keys_says_why_in_the_menu() {
    let mut view = managed("c", "c", UpdateState::Idle);
    if let Some(updates) = view.updates.as_mut() {
        updates.check = Err(NO_KEYS.to_owned());
        updates.about = NO_KEYS.to_owned();
        updates.last_checked_unix = None;
        updates.newest_seen = None;
    }
    let session = Session::new("roman", [1; 16]);
    let mut h = bar(&Fake::new(view), &session, &Relaunch::new(), WITH_MENU);
    h.get_by_label("0.4.2 (a1b2c3d)").click();
    h.run_steps(2);
    h.snapshot_options("update_bar_no_keys", &sw_ui_testkit::snapshot_options());
    h.get_by_label(NO_KEYS);
    assert_eq!(h.get_all_by_label(SWITCH).count(), 2, "the kept releases still switch");
}

/// The app over `session` with the bar over `fake`, restored from `storage`.
fn app(fake: &Arc<Fake>, session: Session, storage: &'static MemStorage, relaunch: &Relaunch) -> Harness<'static, App> {
    let (fake, relaunch) = (fake.clone(), relaunch.clone());
    let mut h = Harness::builder().with_size(vec2(1100.0, 700.0)).build_eframe(move |cc| {
        cc.storage = Some(storage);
        let layered = scopewright::Layered::defaults(sw_settings::tool("0.0.0"));
        let commands = session.commands().clone();
        let mut app = App::with_session(cc, None, crate::ui::fixed, session, layered);
        let updates = Updates::new(fake, UpdatesSettings::default(), relaunch, commands).now_unix(NOW);
        app.show_updates(&cc.egui_ctx, updates);
        app
    });
    h.run_steps(4);
    h
}

/// eframe's storage holding the app's settings with `last` as the release that ran before.
fn ran_before(last: Option<&str>) -> &'static MemStorage {
    let mut storage = MemStorage::default();
    let settings = scopewright::app::Settings { last_release: last.map(str::to_owned), ..Default::default() };
    eframe::set_value(&mut storage, eframe::APP_KEY, &settings);
    Box::leak(Box::new(storage))
}

#[test]
fn the_bar_sits_in_the_bottom_bar_and_tells_of_a_new_release() {
    let fake = Fake::new(managed("c", "c", UpdateState::Idle));
    let mut h = app(&fake, Session::new("roman", [1; 16]), ran_before(Some("b")), &Relaunch::new());
    h.get_by_label("0.4.2 (a1b2c3d)");
    h.get_by_label_contains("Updated to 0.4.2 (a1b2c3d)");
    h.snapshot_options("update_bar_in_app", &sw_ui_testkit::snapshot_options());
    assert_eq!(fake.marks.load(Ordering::Relaxed), 1, "the trial ends once, after the first frame");

    let mut saved = MemStorage::default();
    eframe::App::save(h.state_mut(), &mut saved);
    let settings: scopewright::app::Settings = eframe::get_value(&saved, eframe::APP_KEY).expect("saved");
    assert_eq!(settings.last_release.as_deref(), Some("c"), "the next start compares with this one");
}

#[test]
fn restart_in_the_bottom_bar_asks_first_while_a_capture_records() {
    let fake = Fake::new(managed("b", "c", UpdateState::Idle));
    // on the host's clock the recording's ruler moves between runs
    let session = Session::on_clock("roman", [1; 16], Arc::new(crate::agents::StillClock));
    let relaunch = Relaunch::new();
    recording(&session);
    let mut h = app(&fake, session, ran_before(Some("b")), &relaunch);
    h.get_by_label(RESTART).click();
    h.run_steps(4);
    h.snapshot_options("update_bar_in_app_confirm", &sw_ui_testkit::snapshot_options());
    h.get_by_label("Restart anyway").click();
    h.run_steps(2);
    assert!(relaunch.planned().is_some(), "restarted on the answer");
}

#[test]
fn the_same_release_again_or_a_first_start_tells_nothing() {
    for before in [Some("c"), None] {
        let fake = Fake::new(managed("c", "c", UpdateState::Idle));
        let h = app(&fake, Session::new("roman", [1; 16]), ran_before(before), &Relaunch::new());
        assert!(h.query_by_label_contains("Updated to").is_none(), "ran before: {before:?}");
    }
}

#[test]
fn a_build_that_does_not_update_itself_tells_nothing_and_keeps_the_last_release() {
    let fake = Fake::new(unmanaged("0.4.2 (a1b2c3d), a development build"));
    let mut h = app(&fake, Session::new("roman", [1; 16]), ran_before(Some("b")), &Relaunch::new());
    assert!(h.query_by_label_contains("Updated to").is_none());
    let mut saved = MemStorage::default();
    eframe::App::save(h.state_mut(), &mut saved);
    let settings: scopewright::app::Settings = eframe::get_value(&saved, eframe::APP_KEY).expect("saved");
    assert_eq!(settings.last_release.as_deref(), Some("b"));
}

#[test]
fn the_updates_commands_act_on_the_bars_source() {
    let fake = Fake::new(managed("b", "c", UpdateState::Idle));
    let (session, relaunch) = (Session::new("roman", [1; 16]), Relaunch::new());
    let _h = app(&fake, session.clone(), ran_before(None), &relaunch);
    let (updates, cx) = (session.served().updates(), CallContext::local());

    let status = block_on(updates.status(&cx)).expect("readable");
    assert_eq!(status.running.as_str(), "0.4.1 (9f8e7d6)");
    assert!(status.restart_offered, "c is installed, b runs");
    assert_eq!(status.state, CheckStateOwned::Idle);
    block_on(updates.check(&cx)).expect("a check starts");
    assert_eq!(fake.checks.load(Ordering::Relaxed), 1);
    let nothing = block_on(updates.download(&cx));
    assert!(matches!(nothing, Err(CallError::Api(UpdatesError::NothingToDownload))), "{nothing:?}");
    let unknown = block_on(updates.switch(&cx, MaxLen::new("z".to_owned()).expect("short")));
    assert!(matches!(unknown, Err(CallError::Api(UpdatesError::UnknownRelease))), "{unknown:?}");
    block_on(updates.switch(&cx, MaxLen::new("b".to_owned()).expect("short"))).expect("b is kept");
    assert_eq!(*fake.switched.lock().unwrap_or_else(PoisonError::into_inner), ["b"]);

    recording(&session);
    let refused = block_on(updates.restart(&cx, false));
    assert!(matches!(refused, Err(CallError::Api(UpdatesError::Recording))), "{refused:?}");
    assert!(relaunch.planned().is_none());
    block_on(updates.restart(&cx, true)).expect("anyway");
    assert_eq!(relaunch.planned().expect("planned").program, PathBuf::from(PROGRAM));

    fake.set(managed("c", "c", UpdateState::Checking { manual: true }));
    let busy = block_on(updates.check(&cx));
    assert!(matches!(busy, Err(CallError::Unavailable(_))), "a check runs already: {busy:?}");
    let same = block_on(updates.restart(&cx, true));
    assert!(matches!(same, Err(CallError::Api(UpdatesError::NothingNewer))), "{same:?}");
}

/// A throwaway key pair's public key, as the line of a `minisign.pub` file.
fn test_key() -> String {
    KeyPair::generate_unencrypted_keypair(KeyAlgorithm::Ed25519)
        .expect("a throwaway key pair")
        .pk
        .to_base64()
}

#[test]
fn release_keys_read_from_their_files() {
    assert!(scopewright::updates::keys(None).expect("no keys is a build state").is_none());
    let (release, backup) = (test_key(), test_key());
    let file = format!("untrusted comment: minisign public key\n{release}\n");
    assert!(scopewright::updates::keys(Some((&file, &backup))).expect("two keys").is_some());
    assert!(scopewright::updates::keys(Some(("not a key", &backup))).is_err());
    assert!(scopewright::updates::keys(Some((&release, &release))).is_err(), "two equal keys");
}

/// The updater of a release installed in a scratch root with `keys`, an older release kept beside it, and the
/// older release's id; no check of its own for a day.
fn installed(root: &std::path::Path, keys: Option<ve_release::manifest::Keys>) -> (Watched, String) {
    let layout = Layout::new(root, sw_launch::LAUNCHER.program);
    let add = |version: &str, commit: &str| {
        let build = root.join("build");
        std::fs::create_dir_all(&build).expect("a build folder");
        std::fs::write(build.join(sw_launch::LAUNCHER.program), "#!/bin/sh\n").expect("a program");
        let installed = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let info = ReleaseInfo {
            version: version.to_owned(),
            commit: Some(commit.to_owned()),
            source: Source::Installer,
            installed,
        };
        let id = layout.add_dir(&build, &info).expect("a kept release");
        std::fs::remove_dir_all(&build).expect("the build folder gone");
        id
    };
    let older = add("0.4.1", "9f8e7d6");
    let running = add("0.4.2", "a1b2c3d");
    layout.switch(&running).expect("installed");
    ve_release::trial::mark_good(&layout, &running).expect("proved itself");
    let config = ve_self_update::Config {
        #[cfg(target_os = "linux")]
        place: None,
        ..scopewright::updates::config(layout.program(&running), keys, None)
    };
    let settings = UpdatesSettings {
        start_delay: exact_units::Secs::new(24 * 3600),
        ..UpdatesSettings::default()
    };
    let (tx, rx) = sync_channel(1);
    let releases = SelfManaged::start(config, scopewright::updates::settings_of(&settings), move || {
        // a full channel holds a signal already
        tx.try_send(()).ok();
    });
    (Watched { releases, changed: rx }, older.as_str().to_owned())
}

/// The updater and a signal for each change of its view.
struct Watched {
    releases: SelfManaged,
    changed: std::sync::mpsc::Receiver<()>,
}

impl Watched {
    /// The view once `done` holds for it.
    fn until(&self, what: &str, done: impl Fn(&View) -> bool) -> Arc<View> {
        loop {
            let view = self.releases.view();
            if done(&view) {
                return view;
            }
            self.changed.recv_timeout(PATIENCE).unwrap_or_else(|_| panic!("waited for {what}: {view:#?}"));
        }
    }
}

#[test]
fn a_build_with_keys_may_check() {
    let root = tempfile::tempdir().expect("a scratch root");
    let keys = scopewright::updates::keys(Some((&test_key(), &test_key()))).expect("two keys");
    let (w, _) = installed(root.path(), keys);
    let view = w.until("the updater to read the install", |v| v.updates.is_some());
    assert_eq!(view.updates.as_ref().map(|u| u.check.clone()), Some(Ok(())), "{view:#?}");
}

#[test]
fn a_build_without_keys_never_checks_but_lists_and_switches() {
    let root = tempfile::tempdir().expect("a scratch root");
    let (w, older) = installed(root.path(), None);
    let view = w.until("the updater to read the install", |v| v.updates.is_some());
    assert_eq!(view.updates.as_ref().map(|u| u.check.clone()), Some(Err(NO_KEYS.to_owned())));
    assert!(view.releases.iter().any(|r| r.id == older && r.switch.is_ok()), "{view:#?}");
    w.releases.switch(&older);
    w.until("the switch", |v| v.installed.as_deref() == Some(older.as_str()));
}
