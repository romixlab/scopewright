//! Grants kept on this PC: for which agent, call and device a yes for always counts, and what the file of them does.

use super::{BENCH, at, cycle, device};
use crate::{Actors, Call, Connection, Device, FarText, Joining, Named, Nth, ProjectKey, Rights, Ruling, Settings, Settled, Tile, Trust};
use std::path::{Path, PathBuf};
use sw_actors_api::{ActorsError, ApprovalFilter};
use sw_api_types::{
    ActorKind, AnswerOwned, ApprovalId, Authority, DeviceMatchOwned, Effects, Face, GrantId, KEPT_GRANTS_MAX, KeepsOwned, KeptGrantsOwned,
    NotKept, PolicyOwned, SessionId, WallTime,
};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// A board by its serial number, and the same model by its port alone.
const BOARD: &str = "usb:c0de:cafe:A1";
const PORT: &str = "usb:c0de:cafe@3-1.2";
/// The zero of the session's clock in these tests, on the calendar.
const WALL_ZERO: i64 = 1_798_250_000_000_000_000;

/// A Scopewright of this person whose list lies in `folder`.
fn app(folder: &Path) -> Actors {
    let actors = Actors::new("roman", Settings::default(), at(0)).expect("the person joins");
    actors.keep_in(folder, WallTime::new(Nanos::new(WALL_ZERO)));
    actors
}

fn list(folder: &Path) -> PathBuf {
    folder.join("grants.json")
}

/// An agent called `name` joins on `connection` from `tile`.
fn joins(actors: &Actors, (connection, name): (u32, &str), tile: Tile) -> Connection {
    let joining = Joining { name, kind: ActorKind::Agent, face: Face::Mcp, client: None };
    actors.join_named(Connection(connection), (&joining, tile), at(0)).expect("it joins");
    Connection(connection)
}

fn claude(id: u64) -> Tile {
    Tile::here(id).running("Claude")
}

/// The agent on `connection` switches the power of the board under `pw0`.
fn on_board(connection: Connection) -> Call<'static> {
    Call { device: device("pw0", Some(BOARD)), ..cycle(connection) }
}

/// The agent on `connection` sends data out of the app.
fn sends(connection: Connection) -> Call<'static> {
    Call {
        device: Device::App,
        path: "session.exports.start",
        effects: Effects::OUTBOUND,
        ..cycle(connection)
    }
}

/// The approval `call` waits for.
fn held(actors: &Actors, call: &Call<'_>, seconds: i64) -> ApprovalId {
    match actors.rule(call, at(seconds)) {
        Ruling::Held { approval, .. } => approval,
        other => panic!("it asks: {other:?}"),
    }
}

/// The grant that lets `call` run.
fn granted(actors: &Actors, call: &Call<'_>, seconds: i64) -> GrantId {
    match actors.rule(call, at(seconds)) {
        Ruling::Allow { via: Authority::Grant(grant), .. } => grant,
        other => panic!("a grant lets it run: {other:?}"),
    }
}

/// The person answers `call` with a yes for always.
fn always(actors: &Actors, call: &Call<'_>) {
    let approval = held(actors, call, 1);
    actors.answer(Connection::LOCAL, approval, AnswerOwned::Always, at(1)).expect("it is kept");
}

fn kept(actors: &Actors) -> KeptGrantsOwned {
    actors.kept_grants(Connection::LOCAL).expect("the person reads them")
}

/// Why a yes to `call` cannot be kept, as its question says and as the answer is refused with.
fn why_not(actors: &Actors, call: &Call<'_>) -> NotKept {
    let approval = held(actors, call, 1);
    let shown = actors.approvals(ApprovalFilter { actor: None, pending: true }, at(1));
    let shown = shown.into_iter().find(|a| a.id == approval).expect("it waits").keeps;
    let KeepsOwned::Not { why } = shown else {
        panic!("it can be kept: {shown:?}")
    };
    let answered = actors.answer(Connection::LOCAL, approval, AnswerOwned::Always, at(1));
    assert_eq!(answered, Err(ActorsError::NotKept { why }));
    actors.answer(Connection::LOCAL, approval, AnswerOwned::Once, at(1)).expect("it still waits");
    why
}

#[test]
fn a_yes_for_always_counts_in_every_project_and_after_a_restart() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let first = app(folder.path());
    let one = joins(&first, (20, "Claude"), claude(1));
    let Ruling::Held { approval, mut waiter, .. } = first.rule(&sends(one), at(1)) else {
        panic!("it asks")
    };
    first.answer(Connection::LOCAL, approval, AnswerOwned::Always, at(1)).expect("it is kept");
    let settled = waiter.try_recv().expect("sent");
    assert!(
        matches!(settled, Some(Settled::Approved { grant: Some(_), .. })),
        "the call itself runs: {settled:?}"
    );

    let key = ProjectKey { session: SessionId(9), nth: Nth(4) };
    let elsewhere = Call { project: Some(Named { key, name: "other" }), ..sends(one) };
    granted(&first, &elsewhere, 2);
    granted(&first, &Call { project: None, ..sends(one) }, 2);
    first.project_closed(BENCH.key);
    granted(&first, &sends(one), 3);

    let second = app(folder.path());
    let two = joins(&second, (30, "Claude 2"), claude(8));
    let grant = granted(&second, &sends(two), 1);
    let [entry] = &**kept(&second).grants else { panic!("one is kept") };
    assert_eq!((entry.id, entry.program.as_str(), entry.effects), (grant, "Claude", Effects::OUTBOUND));
    assert_eq!((&entry.pc, &entry.device, &entry.role), (&None, &None, &None));
    assert_eq!(entry.given.coord.get(), WALL_ZERO + 1_000_000_000);
}

#[test]
fn it_counts_for_its_program_on_its_pc_alone() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let here = joins(&actors, (20, "Claude"), claude(1));
    let build = joins(&actors, (21, "Claude@build 2"), Tile::far(2, "ann@build").running("Claude"));
    let bench = joins(&actors, (22, "Claude@bench 3"), Tile::far(3, "bench").running("Claude"));
    let codex = joins(&actors, (23, "Codex"), Tile::here(4).running("Codex"));
    always(&actors, &sends(here));
    for other in [build, bench, codex] {
        held(&actors, &sends(other), 2);
    }
    always(&actors, &on_board(build));
    held(&actors, &on_board(here), 3);
    held(&actors, &on_board(bench), 3);
    granted(&actors, &on_board(build), 3);
    let pcs: Vec<Option<String>> = kept(&actors).grants.iter().map(|g| g.pc.as_ref().map(|pc| pc.as_str().to_owned())).collect();
    assert_eq!(pcs, [None, Some("ann@build".to_owned())]);
}

#[test]
fn a_question_names_the_other_pc() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let build = joins(&actors, (21, "Claude@build 2"), Tile::far(2, "ann@build").running("Claude"));
    let here = joins(&actors, (20, "Claude"), claude(1));
    held(&actors, &sends(build), 1);
    held(&actors, &sends(here), 1);
    let waiting = actors.approvals(ApprovalFilter { actor: None, pending: true }, at(1));
    let pcs: Vec<Option<&str>> = waiting.iter().map(|a| a.runs_on.as_ref().map(|pc| pc.as_str())).collect();
    assert_eq!(pcs, [None, Some("ann@build")], "newest first");
}

#[test]
fn it_covers_its_effects_on_its_one_device_under_any_role() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    always(&actors, &on_board(agent));
    granted(&actors, &Call { device: device("pw7", Some(BOARD)), ..cycle(agent) }, 2);
    held(&actors, &Call { device: device("pw0", Some("usb:c0de:cafe:B2")), ..cycle(agent) }, 2);
    held(&actors, &Call { device: Device::App, ..cycle(agent) }, 2);
    held(
        &actors,
        &Call {
            effects: Effects::ACTUATE.union(Effects::RESET),
            ..on_board(agent)
        },
        2,
    );
}

#[test]
fn what_cannot_be_kept_says_why() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    let typed = joins(&actors, (21, "Command"), Tile::here(2));
    let files = ["/bench/AGENTS.md".to_owned()];
    let app_call = sends(agent);
    let cases = [
        (Call { rights: Rights::Asks, ..app_call }, NotKept::EachTime),
        (Call { rights: Rights::Asks, once: true, ..app_call }, NotKept::EachTime),
        (Call { instructions: &files, ..app_call }, NotKept::EachTime),
        (Call { effects: Effects::NONE, ..app_call }, NotKept::Undeclared),
        (Call { device: device("pw0", Some(PORT)), ..app_call }, NotKept::Device),
        (Call { device: device("pw0", Some("usb:c0de:cafe:")), ..app_call }, NotKept::Device),
        (Call { device: device("pw0", Some("rtt:123:stm32")), ..app_call }, NotKept::Device),
        (Call { device: device("pw0", Some("can:1:5")), ..app_call }, NotKept::Device),
        (Call { device: device("pw0", None), ..app_call }, NotKept::Device),
        (sends(typed), NotKept::NoAgent),
        (Call { path: "picture.window", ..app_call }, NotKept::Guarded),
        (Call { path: "picture.private_tile", ..app_call }, NotKept::Guarded),
        (Call { path: "picture.save_window", ..app_call }, NotKept::Guarded),
        (Call { path: "updates.switch", effects: Effects::PERSIST, ..app_call }, NotKept::Guarded),
    ];
    for (call, why) in cases {
        assert_eq!(why_not(&actors, &call), why, "{call:?}");
    }
    assert!(kept(&actors).grants.is_empty());
    assert!(!list(folder.path()).exists(), "nothing was written");
}

#[test]
fn an_agent_in_no_tile_gets_none_by_taking_the_name() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    always(&actors, &sends(agent));
    let joining = Joining {
        name: "Claude",
        kind: ActorKind::Agent,
        face: Face::Mcp,
        client: Some("Claude"),
    };
    actors.join(Connection(40), &joining, at(1)).expect("it joins");
    assert_eq!(why_not(&actors, &sends(Connection(40))), NotKept::NoAgent);
}

#[test]
fn a_persons_own_rule_asks_and_a_refusal_holds_whatever_is_kept() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    always(&actors, &sends(agent));
    let with = |decision| {
        let mut rules = actors.policy().rules.into_inner();
        rules.retain(|rule| !matches!(rule.device, DeviceMatchOwned::App));
        let mut first = rules.first().expect("the default has rules").clone();
        first.actor = sw_api_types::ActorMatch::Kind(ActorKind::Agent);
        (first.device, first.effects, first.decision) = (DeviceMatchOwned::App, Effects::OUTBOUND, decision);
        rules.insert(0, first);
        let policy = PolicyOwned { rules: MaxLen::new(rules).expect("few") };
        actors.set_policy(Connection::LOCAL, policy).expect("the person sets it");
    };
    with(sw_api_types::Decision::Ask);
    assert_eq!(why_not(&actors, &sends(agent)), NotKept::OwnRule);
    with(sw_api_types::Decision::Refuse);
    assert!(matches!(actors.rule(&sends(agent), at(2)), Ruling::Refuse { .. }));
}

#[test]
fn a_stop_holds_and_after_it_the_kept_grant_counts_again() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    always(&actors, &sends(agent));
    let id = actors.me(agent).expect("it is here").id;
    actors.stop(Connection::LOCAL, Some(id)).expect("stopped");
    assert!(matches!(actors.rule(&sends(agent), at(2)), Ruling::Refuse { .. }));
    actors.resume(Connection::LOCAL, id).expect("resumed");
    granted(&actors, &sends(agent), 3);
}

#[test]
fn only_a_person_keeps_reads_and_takes_back() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    let approval = held(&actors, &sends(agent), 1);
    assert_eq!(actors.answer(agent, approval, AnswerOwned::Always, at(1)), Err(ActorsError::NotAPerson));
    assert!(!list(folder.path()).exists(), "nothing was written for it");
    actors.answer(Connection::LOCAL, approval, AnswerOwned::Always, at(1)).expect("it is kept");
    let grant = granted(&actors, &sends(agent), 2);
    assert_eq!(actors.kept_grants(agent), Err(ActorsError::NotAPerson));
    assert_eq!(actors.revoke(agent, grant), Err(ActorsError::NotAPerson));
    granted(&actors, &sends(agent), 2);
    actors.revoke(Connection::LOCAL, grant).expect("taken back");
    held(&actors, &sends(agent), 3);
    assert_eq!(actors.revoke(Connection::LOCAL, grant), Err(ActorsError::UnknownGrant));
}

#[test]
fn one_taken_back_in_another_window_counts_no_more_and_no_use_brings_it_back() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let (one, two) = (app(folder.path()), app(folder.path()));
    let agent = joins(&one, (20, "Claude"), claude(1));
    always(&one, &sends(agent));
    let shown = kept(&two);
    let entry = shown.grants.first().expect("the other window lists it");
    two.revoke(Connection::LOCAL, entry.id).expect("taken back");
    // long after, so that a use would be written
    held(&one, &sends(agent), 9_000);
    assert!(kept(&one).grants.is_empty());

    always(&one, &sends(agent));
    let before = one.lock().kept.store().expect("a list");
    let used = before.read().expect("it reads").first().expect("one").clone();
    two.revoke(Connection::LOCAL, kept(&two).grants.first().expect("listed").id).expect("taken back");
    before.used(&used, used.given);
    assert!(kept(&one).grants.is_empty(), "a use noted late adds nothing");
}

#[test]
fn a_use_is_noted_about_once_an_hour() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    always(&actors, &sends(agent));
    let used = |actors: &Actors| {
        let used = kept(actors).grants.first().and_then(|g| g.used).expect("it was used");
        (used.coord.get() - WALL_ZERO) / 1_000_000_000
    };
    granted(&actors, &sends(agent), 1_800);
    assert_eq!(used(&actors), 1);
    granted(&actors, &sends(agent), 3_700);
    assert_eq!(used(&actors), 3_700);
}

#[test]
fn a_file_that_does_not_read_grants_nothing_and_a_new_yes_puts_it_aside() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    always(&actors, &sends(agent));
    let good = std::fs::read_to_string(list(folder.path())).expect("it is there");
    let broken = [
        String::new(),
        good.replace("outbound", "everything"),
        good.replace("outbound", "permanent"),
        good.replace("\"version\": 1", "\"version\": 2"),
        good.replace("\"program\"", "\"for\": 1, \"program\""),
        good.replace("Claude", ""),
        good.get(..good.len() / 2).expect("ASCII").to_owned(),
        " ".repeat(300 << 10) + &good,
    ];
    for text in broken {
        assert_ne!(text, good, "the case changes the file");
        std::fs::write(list(folder.path()), &text).expect("written over");
        let approval = held(&actors, &sends(agent), 2);
        actors.answer(Connection::LOCAL, approval, AnswerOwned::Once, at(2)).expect("it waits");
        let shown = kept(&actors);
        assert!(shown.grants.is_empty());
        assert!(shown.trouble.expect("it says why").contains("grants.json"), "it names the file");
    }
    always(&actors, &sends(agent));
    granted(&actors, &sends(agent), 3);
    assert!(folder.path().join("grants.json.broken").exists(), "the old one is kept beside");
    assert_eq!(kept(&actors).trouble, None);
}

#[cfg(unix)]
#[test]
fn a_file_others_may_write_grants_nothing() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    always(&actors, &sends(agent));
    let mode = |path: &Path, mode| std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("set");
    mode(&list(folder.path()), 0o620);
    held(&actors, &sends(agent), 2);
    mode(&list(folder.path()), 0o600);
    mode(folder.path(), 0o770);
    held(&actors, &sends(agent), 2);
    mode(folder.path(), 0o700);
    granted(&actors, &sends(agent), 2);
    let aside = folder.path().join("other.json");
    std::fs::rename(list(folder.path()), &aside).expect("moved");
    symlink(&aside, list(folder.path())).expect("linked");
    held(&actors, &sends(agent), 2);
}

/// A list lies in a folder that was open to others: the next yes begins a new list and takes nothing over from it.
#[cfg(unix)]
#[test]
fn a_list_from_an_open_folder_never_counts_after_the_next_yes() {
    use std::os::unix::fs::PermissionsExt as _;
    let source = tempfile::tempdir().expect("a scratch folder");
    let theirs = app(source.path());
    let one = joins(&theirs, (20, "Claude"), claude(1));
    always(&theirs, &sends(one));
    let folder = tempfile::tempdir().expect("a scratch folder");
    std::fs::copy(list(source.path()), list(folder.path())).expect("put there");
    std::fs::set_permissions(folder.path(), std::fs::Permissions::from_mode(0o777)).expect("set");
    let actors = app(folder.path());
    let two = joins(&actors, (20, "Claude"), claude(1));
    let refused = actors.revoke(Connection::LOCAL, GrantId(1));
    assert!(refused.is_err(), "nothing of it counts, so nothing is taken back: {refused:?}");
    held(&actors, &sends(two), 1);
    always(&actors, &on_board(two));
    assert!(folder.path().join("grants.json.broken").exists(), "it is put aside");
    let mode = std::fs::metadata(folder.path()).expect("there").permissions().mode();
    assert_eq!(mode & 0o777, 0o700, "the folder is this person's again");
    assert_eq!(kept(&actors).grants.len(), 1);
    held(&actors, &sends(two), 2);
    granted(&actors, &on_board(two), 3);
}

#[test]
fn a_busy_or_full_list_keeps_nothing_and_the_call_still_waits() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), claude(1));
    let serial = |n: usize| format!("usb:c0de:cafe:{n}");
    for n in 0..KEPT_GRANTS_MAX {
        let key = serial(n);
        always(&actors, &Call { device: device("pw0", Some(&key)), ..cycle(agent) });
    }
    let approval = held(&actors, &sends(agent), 1);
    let full = actors.answer(Connection::LOCAL, approval, AnswerOwned::Always, at(1));
    assert!(matches!(full, Err(ActorsError::Limit { .. })), "{full:?}");
    let first = kept(&actors).grants.first().expect("one").id;
    let turn = sw_paths::take_turn(&folder.path().join("grants.lock"), core::time::Duration::ZERO).expect("free");
    let busy = Err(ActorsError::NotKept { why: NotKept::Busy });
    assert_eq!(actors.revoke(Connection::LOCAL, first), busy);
    drop(turn);
    assert_eq!(kept(&actors).grants.len(), KEPT_GRANTS_MAX, "it still counts, as was said");
    actors.answer(Connection::LOCAL, approval, AnswerOwned::Once, at(1)).expect("the call still waits");
}

#[test]
fn without_a_folder_no_yes_is_kept() {
    let actors = Actors::new("roman", Settings::default(), at(0)).expect("the person joins");
    let agent = joins(&actors, (20, "Claude"), claude(1));
    assert_eq!(why_not(&actors, &sends(agent)), NotKept::NoFiles);
    assert!(kept(&actors).trouble.is_some(), "the page says so");
}

/// The agent on `connection` looks into `file`, which lies outside the app's folders.
fn looks(connection: Connection, file: &Path) -> Call<'_> {
    Call {
        path: "data.preview_import",
        effects: Effects::READ,
        reads: Some(file),
        ..sends(connection)
    }
}

/// The question `approval` as it is shown.
fn question(actors: &Actors, approval: ApprovalId) -> sw_api_types::ApprovalOwned {
    let all = actors.approvals(ApprovalFilter { actor: None, pending: true }, at(1));
    all.into_iter().find(|a| a.id == approval).expect("it waits")
}

#[test]
fn a_yes_to_reading_files_is_a_kind_of_its_own() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let far = |id| Tile::far(id, "ann@build").running("Claude");
    let agent = joins(&actors, (20, "Claude"), far(1));
    let (one, other) = (Path::new("/lab/a.csv"), Path::new("/lab/b.csv"));

    // kept yeses to send and to save do not cover it, nor does it cover them
    always(&actors, &sends(agent));
    let asked = question(&actors, held(&actors, &looks(agent, one), 1));
    assert_eq!(asked.reads.as_ref().map(|file| file.as_str()), Some("/lab/a.csv"));
    assert!(asked.grants.is_none(), "no grant for the session: {asked:?}");
    actors.answer(Connection::LOCAL, asked.id, AnswerOwned::Once, at(1)).expect("answered");
    assert!(actors.asks_to_read(agent), "once is once");
    always(&actors, &looks(agent, one));
    let grant = granted(&actors, &looks(agent, other), 2);
    assert!(!actors.asks_to_read(agent));
    let saves = Call {
        effects: Effects::PERSIST,
        path: "layouts.import",
        ..looks(agent, one)
    };
    let left = question(&actors, held(&actors, &saves, 2));
    assert!(left.reads.is_none(), "only its effects still ask: {left:?}");
    assert_eq!(left.grants, Some(Effects::PERSIST));

    let shown = kept(&actors);
    let files = shown.grants.iter().find(|grant| grant.files).expect("one for files");
    assert_eq!((files.id, files.effects, files.device.is_none()), (grant, Effects::NONE, true));
    assert_eq!(shown.grants.len(), 2);

    // after a restart, for the program on that PC alone
    let again = app(folder.path());
    let same = joins(&again, (30, "Claude"), far(5));
    granted(&again, &looks(same, one), 3);
    let elsewhere = joins(&again, (31, "Claude 2"), Tile::far(6, "ann@lab").running("Claude"));
    held(&again, &looks(elsewhere, one), 3);
    let files = kept(&again).grants.iter().find(|grant| grant.files).expect("still there").id;
    again.revoke(Connection::LOCAL, files).expect("taken back");
    held(&again, &looks(same, one), 4);
}

#[test]
fn a_kept_yes_to_files_covers_the_scripts_that_agent_wrote_whoever_runs_them() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), Tile::far(1, "ann@build").running("Claude"));
    let theirs = actors.far_text_by(actors.me(agent).expect("it is here").id);
    let file = Path::new("/lab/a.csv");
    let runs = |id: u32, far: FarText| {
        let script = Connection(id);
        let name = format!("sweep {id}");
        actors.join_script(script, Connection::LOCAL, (&name, Trust::Every), at(1)).expect("it joins");
        actors.holds_far_text(script, far);
        script
    };
    let (one, both) = (runs(40, theirs.clone()), runs(41, theirs.with(FarText::Unknown)));
    let asked = question(&actors, held(&actors, &looks(one, file), 1));
    assert_eq!(asked.runs_on.as_ref().map(|pc| pc.as_str()), Some("ann@build"));
    let of_both = question(&actors, held(&actors, &looks(both, file), 1));
    assert!(matches!(of_both.keeps, KeepsOwned::Not { .. }), "{of_both:?}");
    assert!(actors.is_far(one) && actors.asks_to_read(one));

    always(&actors, &looks(agent, file));
    granted(&actors, &looks(one, file), 2);
    assert!(!actors.asks_to_read(one));
    held(&actors, &looks(both, file), 2);
    assert!(!actors.is_far(runs(42, FarText::Absent)), "a script of the person alone");

    // what such a script writes is that agent's too, also once it ended
    let script = actors.me(one).expect("it runs").id;
    actors.leave(one);
    assert!(actors.far_text_by(script).is_far());
}

#[test]
fn one_question_asks_for_the_file_and_the_effects_and_keeps_the_file_alone() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), Tile::far(1, "ann@build").running("Claude"));
    let file = Path::new("/lab/a.json");
    let saves = Call {
        effects: Effects::PERSIST,
        path: "layouts.import",
        ..looks(agent, file)
    };
    always(&actors, &saves);
    let [grant] = &**kept(&actors).grants else { panic!("one") };
    assert!(grant.files && grant.effects.is_empty(), "{grant:?}");
    let left = question(&actors, held(&actors, &saves, 2));
    assert!(left.reads.is_none(), "{left:?}");
    actors.answer(Connection::LOCAL, left.id, AnswerOwned::Always, at(2)).expect("kept");
    granted(&actors, &saves, 3);
}

#[test]
fn a_stopped_agent_reads_no_file_elsewhere_and_a_path_too_long_is_only_refused() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let actors = app(folder.path());
    let agent = joins(&actors, (20, "Claude"), Tile::far(1, "ann@build").running("Claude"));
    let long = PathBuf::from(format!("/{}", "a/".repeat(600)));
    let asked = question(&actors, held(&actors, &looks(agent, &long), 1));
    assert!(asked.args_hidden.get() > 0, "{asked:?}");
    let yes = actors.answer(Connection::LOCAL, asked.id, AnswerOwned::Always, at(1));
    assert!(yes.is_err(), "{yes:?}");
    let id = actors.me(agent).expect("it is here").id;
    actors.stop(Connection::LOCAL, Some(id)).expect("stopped");
    assert!(matches!(actors.rule(&looks(agent, Path::new("/lab/a.csv")), at(2)), Ruling::Refuse { .. }));
}
