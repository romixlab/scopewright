//! A project of one app looked at in another one by a link (SHR-1, SHR-2), both in this process on the loopback of this PC:
//! what the person does at either window, up to the same lanes and the end.

use crate::keep::step_on;
use crate::settled::TestSession;
use crate::ui::{Settled, app_started, layered_at};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use scopewright::{LINK_FIELD, OPEN_IT, TYPE_TITLE};
use std::num::{NonZeroU16, NonZeroU32};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api::Scopewright as _;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{SelectionOwned, SessionTime, TimeRange};
use sw_api::sw_session_api::{Project as _, ProjectPathOwned, Session as _};
use sw_api::sw_view_api::View as _;
use sw_capture::{SeriesTrack, Tick, TrackHints, TrackId};
use sw_commands::Limits;
use sw_paths::Folders;
use sw_settings::ShareSettings;
use sw_share::{Shares, SystemTime};
use sw_share_api::{Share as _, ShareId};
use sw_share_ui::{CONNECT, JOIN_TITLE, NAME_FIELD};
use wire_weaver::CallContext;
use wire_weaver::ww_api::prelude::MaxLen;
use ww_tape::{Element, Magnitude};

type App = Harness<'static, Settled>;

/// The longest wait for the other app; no outcome rests on it.
const WAIT_MAX: Duration = Duration::from_secs(60);

/// An app that keeps its files in `root` and shares on the loopback alone.
fn started(root: &Path, record: [u8; 16]) -> (App, TestSession) {
    let session = TestSession::on_files("roman", record, root.to_owned(), Limits::default()).expect("an untitled project");
    let h = app_started(session.clone(), layered_at(root.join("settings.toml")));
    let across = h.ctx.clone();
    let folders = Folders::under(root.to_owned());
    let shares = Shares::on_loopback(Arc::new(SystemTime::new()), folders, ShareSettings::default(), move || across.request_repaint());
    h.state().app_mut().use_shares(Arc::new(shares));
    (h, session)
}

/// Draws both windows until `is` holds.
fn until(what: &str, (one, other): (&mut App, &mut App), is: impl Fn(&App, &App) -> bool) {
    let deadline = Instant::now() + WAIT_MAX;
    let mut frames = (0, 0);
    while !is(one, other) {
        assert!(
            Instant::now() < deadline,
            "{what}; they show:\n{}\n---\n{}",
            crate::keep::texts(one),
            crate::keep::texts(other)
        );
        step_on(one, &mut frames.0);
        step_on(other, &mut frames.1);
    }
}

fn click(h: &mut App, label: &str) {
    h.get_by_role_and_label(Role::Button, label).click();
    h.run_steps(2);
}

/// Scrolls to the button `label` of the share panel, which is longer than the window, until it stands still.
fn scroll_to(h: &mut App, label: &str) {
    h.get_by_role_and_label(Role::Button, label).scroll_to_me();
    h.run_steps(2);
    let place = |h: &App| h.get_by_role_and_label(Role::Button, label).rect();
    let mut was = place(h);
    loop {
        h.run_steps(2);
        let now = place(h);
        if now == was {
            return;
        }
        was = now;
    }
}

/// Picks `entry` of the File menu.
fn file_menu(h: &mut App, entry: &str) {
    h.get_by_label("File").click();
    h.run_steps(2);
    h.get_by_label(entry).click();
    h.run_steps(2);
}

/// Puts a track of `samples` on the timeline of `session`.
fn on_the_timeline(session: &TestSession, samples: &[i16]) {
    let captures = session.commands().captures();
    let clock = captures.file_clock(1);
    let mut capture = captures.begin_file(1, clock, None).expect("a run");
    let series = SeriesTrack {
        label: "samples",
        dimensions: &[],
        channels: NonZeroU16::MIN,
        element: Element::I16,
        rate: NonZeroU32::MIN,
        scale: Magnitude::ONE,
    };
    let (_, mut writer) = capture.add_series(&series, Tick(0), TrackHints::default()).expect("a track");
    writer.push_samples(samples).expect("written");
    writer.seal().expect("sealed");
    drop(writer);
    let run = capture.id();
    capture.close().expect("closed");
    captures.place_file(clock, Tick(0)).expect("placed");
    captures.show(run).expect("shown");
}

/// The lanes of the project in front, by name, each with its track.
fn lanes(session: &TestSession) -> Vec<(String, TrackId)> {
    let lanes = session.commands().captures().lanes().expect("the store reads");
    let mut lanes: Vec<_> = lanes.facts().map(|lane| (lane.display.clone(), lane.id)).collect();
    lanes.sort();
    lanes
}

/// Clicks Copy link's command: the text of link 1, as the clipboard gets it.
fn link(session: &TestSession) -> String {
    let link = block_on(session.served().share().link(&CallContext::local(), ShareId(1)));
    link.expect("the person may have it").0.to_string()
}

/// Two apps with one project between them: the owner's, and that of the guest Ada, who was let in.
struct Two {
    owner: App,
    shared: TestSession,
    guest: App,
    opened: TestSession,
    /// The secret of the link.
    secret: String,
    /// The files of the two apps.
    _folders: [tempfile::TempDir; 2],
}

/// [two_apps_with] a short track.
fn two_apps() -> Two {
    two_apps_with(&[0, 1_000, -1_000, 0])
}

/// Shares a project with a track of `samples` from one app and opens it in the other, as the two persons do it.
fn two_apps_with(samples: &[i16]) -> Two {
    let (here, there) = (tempfile::tempdir().expect("a folder"), tempfile::tempdir().expect("another"));
    let (mut owner, shared) = started(here.path(), [1; 16]);
    let (mut guest, opened) = started(there.path(), [2; 16]);
    on_the_timeline(&shared, samples);
    let file = here.path().join("projects/bench.wwt");
    let path = ProjectPathOwned(MaxLen::new(file.to_str().expect("text").to_owned()).expect("short"));
    block_on(shared.served().session().project().save_as(&CallContext::local(), path)).expect("saved");

    // the owner makes a link
    file_menu(&mut owner, "Share by a link…");
    until("the panel is ready", (&mut owner, &mut guest), |owner, _| {
        owner
            .query_by_role_and_label(Role::Button, "Make a link")
            .is_some_and(|make| !make.accesskit_node().is_disabled())
    });
    click(&mut owner, "Make a link");
    until("the link is listed", (&mut owner, &mut guest), |owner, _| {
        owner.query_by_label("Copy link").is_some()
    });
    let text = link(&shared);
    let secret = text.split_once('#').expect("a link has one").1.to_owned();

    // the guest pastes it, is asked, and says a name
    file_menu(&mut guest, "Open link…");
    until("it asks for a link", (&mut owner, &mut guest), |_, guest| {
        guest.query_by_label(TYPE_TITLE).is_some()
    });
    guest.get_by_role_and_label(Role::TextInput, LINK_FIELD).type_text(&text);
    guest.run_steps(2);
    assert!(!crate::keep::texts(&guest).contains(&secret), "the window does not show the secret");
    click(&mut guest, OPEN_IT);
    until("it asks before it connects", (&mut owner, &mut guest), |_, guest| {
        guest.query_by_label(JOIN_TITLE).is_some()
    });
    guest.get_by_role_and_label(Role::TextInput, NAME_FIELD).type_text("Ada");
    guest.run_steps(2);
    click(&mut guest, CONNECT);

    // the owner says yes, and the project opens at the guest
    until("the owner is asked", (&mut owner, &mut guest), |owner, _| {
        owner.query_by_label("Let Ada in").is_some()
    });
    assert!(owner.query_by_label("1 guest asks to look").is_some(), "the bottom bar says so");
    click(&mut owner, "Let Ada in");
    let own = lanes(&shared);
    assert!(!own.is_empty(), "the project has lanes");
    until("the guest sees the same lanes", (&mut owner, &mut guest), |_, _| lanes(&opened) == own);
    let shown = block_on(opened.served().session().current(&CallContext::local())).expect("it is in front");
    assert!(shown.read_only, "it is looked at only");
    Two { owner, shared, guest, opened, secret, _folders: [here, there] }
}

#[test]
fn a_link_opens_in_a_second_app_with_the_same_lanes_until_its_owner_ends_it() {
    let Two {
        mut owner,
        mut guest,
        secret,
        shared: _shared,
        opened: _opened,
        _folders,
    } = two_apps();

    // the end cuts at once
    click(&mut owner, "End all links");
    until("the guest is told", (&mut owner, &mut guest), |_, guest| {
        guest.query_by_label_contains("The owner ended this").is_some()
    });
    for shown in [&owner, &guest] {
        assert!(!crate::keep::texts(shown).contains(&secret), "no window shows the secret");
    }
    for h in [owner, guest] {
        h.state().app_mut().session().commands().quit();
    }
}

/// A project larger than the longest message of a link opens, and the guest reads all of its samples at once (SHR-1).
#[test]
fn a_long_recording_reaches_the_guest_whole() {
    // noise, which does not pack: 2 MiB, where one answer holds 255 KiB
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let noise = core::iter::repeat_with(|| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        i16::from_le_bytes([state.to_le_bytes()[0], state.to_le_bytes()[1]])
    });
    let samples: Vec<i16> = noise.take(1 << 20).collect();
    let two = two_apps_with(&samples);
    let captures = two.opened.commands().captures();
    let (_, track) = lanes(&two.opened)[0];
    let run = captures
        .lanes()
        .expect("the store reads")
        .facts()
        .find(|lane| lane.id == track)
        .expect("listed")
        .run;
    let held = captures.store().read_run(run).expect("the run reads");
    let read = held.chain_of(track).samples::<i16>(track, None);
    let read: Vec<i16> = read.expect("the link brings them").runs.into_iter().flat_map(|run| run.values).collect();
    assert!(read == samples, "each sample as it was recorded");
    quit(two);
}

#[test]
fn a_shared_link_on_the_command_line_connects_nothing_and_is_not_shown() {
    let here = tempfile::tempdir().expect("a folder");
    let (mut h, _session) = started(here.path(), [3; 16]);
    h.state().app_mut().open_link("https://scopewright.vhrd.tech/s#cGxhbnRlZA");
    h.run_steps(4);
    assert!(h.query_by_label(JOIN_TITLE).is_none(), "nothing asks to connect");
    assert!(!crate::keep::texts(&h).contains("cGxhbnRlZA"), "and nothing shows the secret");
}

/// Puts the pointer of `h` on its timeline, `share` of the way across it.
fn points(h: &mut App, share: f32) {
    let screen = h.ctx.content_rect();
    let x = screen.left() + screen.width() * share;
    let down = (0..40).map(|step| egui::pos2(x, screen.top() + screen.height() * step as f32 / 40.0));
    // not the first place, which may be at the edge of the lanes
    let on_lanes = down.filter(|at| sw_timeline_ui::time_at(&h.ctx, *at).is_some()).nth(1);
    h.event(egui::Event::PointerMoved(on_lanes.expect("the timeline shows")));
    h.run_steps(2);
}

/// The time the timeline of `h` shows, in nanoseconds of its session.
fn shown(h: &App) -> [i64; 2] {
    let (from, to) = sw_timeline_ui::shown_span(&h.ctx).expect("a timeline");
    [from.raw(), to.raw()]
}

/// Zooms the timeline of `h` under its pointer, as two fingers or Ctrl and the wheel do.
fn zoom(h: &mut App) {
    let before = shown(h);
    h.event(egui::Event::Zoom(2.0));
    h.run_steps(4);
    assert_ne!(shown(h), before, "the timeline zooms");
}

/// Points on both timelines and waits until each shows the cursor of the other.
fn until_they_meet(two: &mut Two) {
    // the strip of names takes room over the lanes, which move from under a pointer put there before
    until("each names the other", (&mut two.owner, &mut two.guest), |owner, guest| {
        let names = |h: &App, name: &str| h.query_by_role_and_label(Role::Button, name).is_some();
        names(owner, "Ada") && names(guest, "Owner")
    });
    points(&mut two.owner, 0.5);
    points(&mut two.guest, 0.7);
    until("each sees the other's cursor", (&mut two.owner, &mut two.guest), |owner, guest| {
        owner.query_by_label("Cursor of Ada").is_some() && guest.query_by_label("Cursor of Owner").is_some()
    });
}

fn quit(two: Two) {
    for h in [two.owner, two.guest] {
        h.state().app_mut().session().commands().quit();
    }
}

#[test]
fn two_apps_show_each_others_cursor_and_selection_until_the_guest_is_ended() {
    let mut two = two_apps();
    until_they_meet(&mut two);
    let [start, end] = shown(&two.owner).map(|at| SessionTime::new(Nanos::new(at)));
    let selection = SelectionOwned {
        items: MaxLen::default(),
        range: Some(TimeRange { start, end }),
        tracks: MaxLen::default(),
    };
    block_on(two.shared.served().view().select(&CallContext::local(), selection)).expect("the owner selects");
    until("the guest sees what the owner selected", (&mut two.owner, &mut two.guest), |_, guest| {
        guest.query_by_label("Selection of Owner").is_some()
    });

    scroll_to(&mut two.owner, "End Ada");
    click(&mut two.owner, "End Ada");
    until("nothing of either stays at the other", (&mut two.owner, &mut two.guest), |owner, guest| {
        let is_gone = |h: &App, name: &str| {
            ["Cursor", "Selection"].iter().all(|what| h.query_by_label(&format!("{what} of {name}")).is_none())
                && h.query_by_role_and_label(Role::Button, name).is_none()
        };
        is_gone(owner, "Ada") && is_gone(guest, "Owner")
    });
    quit(two);
}

#[test]
fn the_switches_hide_the_cursors_of_others_and_keep_back_the_own_one() {
    let mut two = two_apps();
    until_they_meet(&mut two);
    two.owner.get_by_label(sw_timeline_ui::SHOW_CURSORS).click();
    until("the owner sees none", (&mut two.owner, &mut two.guest), |owner, _| {
        owner.query_by_label("Cursor of Ada").is_none()
    });
    // the click took the owner's pointer off the lanes
    points(&mut two.owner, 0.5);
    until("the guest still sees the owner's", (&mut two.owner, &mut two.guest), |_, guest| {
        guest.query_by_label("Cursor of Owner").is_some()
    });
    assert!(two.owner.query_by_role_and_label(Role::Button, "Ada").is_some(), "who looks is still named");
    two.owner.get_by_label(sw_timeline_ui::SEND_CURSOR).click();
    until("the guest sees none", (&mut two.owner, &mut two.guest), |_, guest| {
        guest.query_by_label("Cursor of Owner").is_none()
    });
    points(&mut two.owner, 0.6);
    for _ in 0..8 {
        two.owner.step();
        two.guest.step();
        assert!(two.guest.query_by_label("Cursor of Owner").is_none(), "also with the pointer on the lanes");
    }
    quit(two);
}

#[test]
fn each_follows_the_other_until_their_own_scroll() {
    let mut two = two_apps();
    until_they_meet(&mut two);

    // without a click, nothing the other does moves the view
    let before = shown(&two.owner);
    zoom(&mut two.guest);
    points(&mut two.guest, 0.6);
    let ahead = shown(&two.guest);
    for _ in 0..8 {
        two.owner.step();
        two.guest.step();
    }
    assert_eq!(shown(&two.owner), before, "the owner follows nobody");

    click(&mut two.owner, "Ada");
    until("the owner goes where the guest looks", (&mut two.owner, &mut two.guest), |owner, guest| {
        same_length(owner, guest)
    });
    assert_eq!(shown(&two.guest), ahead, "the guest stays");
    assert!(two.owner.query_by_role_and_label(Role::Button, "Stop following Ada").is_some(), "it says so");
    zoom(&mut two.guest);
    until("and on with the guest", (&mut two.owner, &mut two.guest), |owner, guest| same_length(owner, guest));

    // who follows shows no view of their own to go to
    let goes_to_owner = |guest: &App| {
        let name = guest.query_by_role_and_label(Role::Button, "Owner");
        name.is_some_and(|name| !name.accesskit_node().is_disabled())
    };
    until("the guest is told so", (&mut two.owner, &mut two.guest), |_, guest| !goes_to_owner(guest));

    // the owner's own zoom ends it
    points(&mut two.owner, 0.5);
    zoom(&mut two.owner);
    two.owner.run_steps(2);
    assert!(two.owner.query_by_role_and_label(Role::Button, "Stop following Ada").is_none(), "it ended");

    // the other way, ended by Esc
    until("the owner's view is told", (&mut two.owner, &mut two.guest), |_, guest| goes_to_owner(guest));
    click(&mut two.guest, "Owner");
    until("the guest goes where the owner looks", (&mut two.owner, &mut two.guest), |owner, guest| {
        same_length(guest, owner)
    });
    two.guest.key_press(egui::Key::Escape);
    two.guest.run_steps(2);
    assert!(two.guest.query_by_role_and_label(Role::Button, "Stop following Owner").is_none(), "Esc ends it");
    quit(two);
}

/// Whether both show a stretch of time of one length: each session counts from a zero of its own.
fn same_length(one: &App, other: &App) -> bool {
    let [one, other] = [one, other].map(|h| {
        let [from, to] = shown(h);
        to - from
    });
    one.abs_diff(other) <= 2
}
