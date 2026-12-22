//! The panel on a PC no capture backend serves: it opens on a role without a card, says why no sound card is listed,
//! and keeps Record and the bind menu off with that reason. The reasons are those of Linux and of the web build.

use super::{ROLE, SIZE, STEPS_MAX, until, until_shown};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::{MissingOwned, NoBackend};
use std::sync::Arc;
use sw_actors::{Actors, Settings as Grants};
use sw_audio_in::Reach;
use sw_audio_in::place::Place;
use sw_audio_in_ui::{AudioInPanel, Form, View, draw};
use sw_commands::{Clock as _, Commands, SettledTasks, SystemClock};
use sw_devices::{FakeHub, SoundPort};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};

/// Why Linux lists no sound card.
fn linux() -> MissingOwned {
    MissingOwned::NotBuilt {
        system: "Linux".to_owned(),
        through: "ALSA or PipeWire".to_owned(),
    }
}

/// The panel of [ROLE] in a session of the person whose sound cards no backend lists, for `why`, settled.
fn panel(why: MissingOwned) -> (Harness<'static, AudioInPanel>, tempfile::TempDir) {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("roman", Grants::default(), clock.now()).expect("the person joins");
    let tasks = Arc::new(SettledTasks::new());
    let commands = Commands::new(Arc::new(actors), clock, tasks.clone(), [1; 16]);
    let root = tempfile::tempdir().expect("a scratch folder");
    commands.use_folders(sw_paths::Folders::under(root.path().to_owned()));
    let port = SoundPort::new(Arc::new(FakeHub::new()), Arc::new(NoBackend::new(why)));
    commands.use_hub(Arc::new(port));
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let panel = AudioInPanel::new(commands.caller().promises(runtime), ROLE.to_owned());
    let mut h = sw_ui_testkit::settled_with(super::TALL, (manual, tasks), AudioInPanel::ui, panel);
    ve_theme::setup(&h.ctx);
    h.run_steps(6);
    (h, root)
}

/// Asserts the button named `label` is off and says `why` on hover.
fn off_because<S>(h: &mut Harness<'_, S>, label: &str, why: &str) {
    let button = h.get_by_role_and_label(Role::Button, label);
    assert!(button.accesskit_node().is_disabled(), "{label} is off");
    button.hover();
    h.run_steps(2);
    let shown = (0..STEPS_MAX).any(|_| {
        let found = h.query_all_by_label_contains(why).next().is_some();
        if !found {
            h.step();
        }
        found
    });
    assert!(shown, "{label} says {why:?} on hover");
}

#[test]
fn on_linux_the_panel_says_no_backend_lists_the_sound_cards() {
    let why = linux().to_string();
    let (mut h, _root) = panel(linux());
    until_shown(&mut h, &format!("No sound card is listed: {why}."));
    until_shown(&mut h, "No sound card connected.");
    off_because(&mut h, "Bind to another endpoint…", &format!("No sound card is listed: {why}"));
    off_because(&mut h, "Record", &format!("No sound card is listed: {why}"));
}

#[test]
fn in_a_browser_the_panel_says_a_page_opens_no_sound_card() {
    let why = MissingOwned::Browser.to_string();
    let (mut h, _root) = panel(MissingOwned::Browser);
    until_shown(&mut h, &format!("No sound card is listed: {why}."));
    until(&mut h, "Record is off", |h| {
        h.query_by_role_and_label(Role::Button, "Record")
            .is_some_and(|record| record.accesskit_node().is_disabled())
    });
}

/// A snapshot of the panel of a role without a card on a PC whose sound cards are not listed, for `why`.
fn snapshot(name: &str, why: &MissingOwned) {
    let view = View {
        role: ROLE.to_owned(),
        place: Some(Ok(Place {
            role: ROLE.to_owned(),
            unlisted: Some(why.to_string()),
            ..Place::default()
        })),
        reached: Some(Ok(Reach::Absent)),
        ..View::default()
    };
    let mut h = Harness::builder().with_size(SIZE).wgpu().build_ui_state(
        |ui, (view, form): &mut (View, Form)| {
            draw(ui, view, form);
        },
        (view, Form::default()),
    );
    ve_theme::setup(&h.ctx);
    h.ctx.set_theme(egui::Theme::Dark);
    h.run_steps(4);
    h.snapshot_options(name, &sw_ui_testkit::snapshot_options());
}

#[test]
fn no_backend_on_linux() {
    snapshot("08_no_backend_linux_dark", &linux());
}

#[test]
fn no_backend_in_a_browser() {
    snapshot("09_no_backend_browser_dark", &MissingOwned::Browser);
}
