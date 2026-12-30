//! Where a project keeps its scripts (SCR-1): each at the path `scripts/<name>`, and those of an older version, which are read
//! and do not run until they are brought in.

use crate::Bench;
use crate::data::path;
use crate::data_settings::{keep_as_before, keep_item};
use crate::project::at;
use crate::scripts::{CYCLE, Lines, called, person, refusal, text, with_scripts};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, EntryChangeOwned, EntryKindOwned, EntryQueryOwned, EntrySort, OldItems};
use sw_api_types::{DataPathOwned, DataPlaceOwned};
use sw_exports_api::Exports as _;
use sw_items::project_script::{PROJECT_SCRIPT_PATH, ProjectScriptOwned, ScriptPurpose};
use sw_script_api::{ScriptId, ScriptRevision, ScriptUse, Scripts as _, ScriptsError};
use sw_session_api::{History as _, Project as _, Session as _};
use sw_settings::ScriptsSettings;
use wire_weaver::call::ErrorKind;
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
use ww_si::Count;

/// The scripts of the older version: number, name, use, revision and text.
const OLD: [(u32, &str, ScriptPurpose, u32, &str); 3] = [
    (3, "power", ScriptPurpose::Program, 7, CYCLE),
    (5, "ripple: 5 V", ScriptPurpose::Analysis, 2, "ripple"),
    (6, "sensor", ScriptPurpose::Decoder, 1, "sensor"),
];
const GROUPS: &str = r#"{"eventfull.csv":{"separator":"Semicolon"}}"#;

/// A project an older version wrote on another PC, in `file`.
async fn older(file: &Path) {
    let theirs = Bench::on_files_at([9; 16], crate::WALL_ZERO);
    for (id, name, used_as, revision, holds) in OLD {
        let script = ProjectScriptOwned {
            id,
            // the greatest number given, of a script removed since
            given: 8,
            name: text(name),
            used_as,
            revision,
            text: text(holds),
        };
        keep_item(&theirs, PROJECT_SCRIPT_PATH, script.to_ww_bytes_owned().expect("it writes"));
    }
    keep_as_before(&theirs, GROUPS);
    theirs.served.session().project().save_as(&Bench::person(), at(file)).await.expect("saved");
}

/// A bench with the older project of `file` in front.
async fn opened(file: &Path) -> Bench {
    let bench = with_scripts(Bench::on_files());
    bench.served.session().open(&Bench::person(), at(file)).await.expect("opened");
    bench
}

/// Number, revision, whether it is of an older version, and text of each script, by number.
async fn held(bench: &Bench) -> Vec<(u32, u32, bool, String)> {
    let mut held = Vec::new();
    for info in person(bench).list().await {
        let read = person(bench).get(info.script).await;
        held.push((info.script.0, info.revision.0, info.is_old, read.text.to_string()));
    }
    held.sort();
    held
}

/// What [held] says of [OLD].
fn as_written(is_old: bool) -> Vec<(u32, u32, bool, String)> {
    OLD.map(|(id, _, _, revision, holds)| (id, revision, is_old, holds.to_owned())).into()
}

async fn bring_in(bench: &Bench) -> OldItems {
    bench.served.data().bring_in_old(&Bench::person()).await.expect("brought in")
}

/// The entry's new path and nothing else.
fn to(new: &str) -> EntryChangeOwned {
    EntryChangeOwned {
        path: Some(path(new)),
        note: None,
        conditions: None,
        limits: None,
    }
}

fn paths(of: &[&str]) -> MaxLen<Vec<DataPathOwned>, { sw_api::sw_data_api::PATHS_MAX }> {
    MaxLen::new(of.iter().map(|one| path(one)).collect()).expect("few")
}

#[tokio::test(start_paused = true)]
async fn a_script_of_an_older_version_is_read_and_does_not_run() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("older.wwt");
    older(&file).await;
    let bench = opened(&file).await;
    let me = person(&bench);

    assert_eq!(held(&bench).await, as_written(true));
    let power = ScriptId(3);
    let read = me.get(power).await;
    assert_eq!((read.info.name.as_str(), read.info.used_as), ("power", ScriptUse::Program));
    assert_eq!(refusal(me.run(power, false).await), ScriptsError::Old);
    assert_eq!(refusal(me.try_edit(power, read.info.revision, "").await), ScriptsError::Old);
    assert_eq!(refusal(me.remove(power).await), ScriptsError::Old);
    assert_eq!(refusal(bench.served.scripts().rename(&me.1, power, text("other")).await), ScriptsError::Old);
    assert_eq!(held(&bench).await, as_written(true), "no refused command changed one");
}

#[tokio::test(start_paused = true)]
async fn a_save_without_bringing_them_in_loses_none() {
    let kept = tempfile::tempdir().expect("a folder that outlives the benches");
    let (file, again) = (kept.path().join("older.wwt"), kept.path().join("again.wwt"));
    older(&file).await;
    {
        let bench = opened(&file).await;
        let new = person(&bench).program("read clock").await;
        assert_eq!(new, ScriptId(9), "greater than any number the older version gave");
        bench.served.session().project().save_as(&Bench::person(), at(&again)).await.expect("saved");
    }
    let bench = opened(&again).await;
    let mut all = as_written(true);
    all.push((9, 1, false, "read clock".to_owned()));
    assert_eq!(held(&bench).await, all);
    let old = OldItems { scripts: Count::new(3), has_export_settings: true };
    assert_eq!(bring_in(&bench).await, old, "all can still be brought in");
}

#[tokio::test(start_paused = true)]
async fn all_is_brought_in_by_one_step_and_asks_as_new() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("older.wwt");
    older(&file).await;
    let bench = opened(&file).await;
    let me = person(&bench);
    let session = bench.served.session();
    let (exports, history) = (session.exports(), session.history());

    let old = OldItems { scripts: Count::new(3), has_export_settings: true };
    assert_eq!(bring_in(&bench).await, old);
    assert_eq!(held(&bench).await, as_written(false), "each keeps its number, its revision and its text");
    assert_eq!(exports.defaults(&me.1).await.expect("read").project.as_str(), GROUPS);
    assert_eq!(bring_in(&bench).await, OldItems::default(), "nothing is left");

    let power = ScriptId(3);
    assert_eq!(refusal(me.run(power, false).await), ScriptsError::Unseen, "no one saw its list here");
    me.runs_through(power).await;
    let waiting: Vec<u32> = me.list().await.iter().filter(|info| info.waits).map(|info| info.script.0).collect();
    assert_eq!(waiting, [5, 6], "what runs by itself waits for the person");

    history.undo(&me.1).await.expect("one step");
    assert_eq!(held(&bench).await, as_written(true));
    assert_eq!(exports.defaults(&me.1).await.expect("read").project.as_str(), "");
    history.redo(&me.1).await.expect("one step");
    assert_eq!(held(&bench).await, as_written(false));
}

#[tokio::test(start_paused = true)]
async fn a_script_brought_in_gets_another_name_where_its_own_is_taken() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("older.wwt");
    older(&file).await;
    let bench = opened(&file).await;
    let new = person(&bench).program("read clock").await;
    assert_eq!(bring_in(&bench).await.scripts, Count::new(3), "all come in");
    let all = person(&bench).list().await;
    let mut names: Vec<(&str, u32)> = all.iter().map(|info| (info.name.as_str(), info.script.0)).collect();
    names.sort_unstable();
    // a path takes no colon
    assert_eq!(names, [("power", new.0), ("power 2", 3), ("ripple- 5 V", 5), ("sensor", 6)]);
}

#[tokio::test(start_paused = true)]
async fn the_data_page_moves_and_removes_a_script() {
    let bench = with_scripts(Bench::on_files());
    let (me, data) = (person(&bench), bench.served.data());
    let power = me.program(CYCLE).await;
    data.set(&me.1, path("scripts/power"), to("scripts/bench/cycle")).await.expect("moved");
    let read = me.get(power).await;
    assert_eq!((read.info.name.as_str(), read.info.revision), ("bench/cycle", ScriptRevision(1)));
    let all = EntryQueryOwned {
        place: DataPlaceOwned::Project,
        under: None,
        kind: None,
        text: None,
        sort: EntrySort::Path,
    };
    let page = data.list(&me.1, all, None).await.expect("listed");
    let listed: Vec<&str> = page.entries.iter().map(|entry| entry.path.0.as_str()).collect();
    assert_eq!(listed, ["scripts/bench/cycle"]);
    assert!(matches!(page.entries[0].kind, EntryKindOwned::Script { script, is_old: false, .. } if script == power));

    data.remove(&me.1, paths(&["scripts/bench/cycle"])).await.expect("removed");
    assert!(me.list().await.is_empty());
    me.undo().await;
    assert_eq!(called(&me, "bench/cycle").await.script, power);
    me.runs_through(power).await;
}

#[tokio::test(start_paused = true)]
async fn the_data_page_leaves_a_running_script_where_it_is() {
    let bench = Bench::on_files();
    let language = Arc::new(Lines::default());
    language.is_held.store(true, Ordering::Release);
    bench.commands.use_scripts(language.clone(), ScriptsSettings::default());
    let me = person(&bench);
    let power = me.program(CYCLE).await;
    let run = me.run(power, true).await.expect("it starts");
    let refused = bench.served.data().remove(&me.1, paths(&["scripts/power"])).await;
    let kind = refused.expect_err("it runs").kind();
    assert_eq!(kind, Some(ErrorKind::Common));
    assert_eq!(called(&me, "power").await.script, power);
    language.is_held.store(false, Ordering::Release);
    me.ended(run).await;
    bench.served.data().remove(&me.1, paths(&["scripts/power"])).await.expect("it ended");
}

#[tokio::test(start_paused = true)]
async fn no_version_brings_a_number_back_that_lies_elsewhere() {
    let bench = with_scripts(Bench::on_files());
    let (me, data) = (person(&bench), bench.served.data());
    let power = me.program(CYCLE).await;
    data.set(&me.1, path("scripts/power"), to("scripts/cycle")).await.expect("moved");
    me.create("power", ScriptUse::Program, "read clock").await;
    let versions = data.versions(&me.1, path("scripts/power"), None).await.expect("told").versions;
    for version in versions.iter() {
        // the current one needs no way back, and one of the script that moved is refused
        drop(data.go_back(&me.1, path("scripts/power"), version.version).await);
    }
    let numbers: Vec<ScriptId> = me.list().await.iter().map(|info| info.script).collect();
    assert_eq!(numbers.iter().filter(|number| **number == power).count(), 1, "{numbers:?}");
    assert_eq!(called(&me, "cycle").await.script, power);
}

#[tokio::test(start_paused = true)]
async fn a_version_of_a_script_is_in_use_at_once() {
    let bench = with_scripts(Bench::on_files());
    let (me, data) = (person(&bench), bench.served.data());
    let power = me.program(CYCLE).await;
    me.edit(power, "read clock").await;
    let versions = data.versions(&me.1, path("scripts/power"), None).await.expect("told").versions;
    data.go_back(&me.1, path("scripts/power"), versions.last().expect("the first one").version)
        .await
        .expect("back");
    assert_eq!(me.get(power).await.text.as_str(), CYCLE);
}
