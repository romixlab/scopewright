//! A yes counts for what the person was shown: the bytes, the entries and the place as they were asked about (DATA-9).

use crate::Bench;
use crate::data::{path, use_asks};
use crate::data_files::{NOTES, api_error, part, projects, put, read, take};
use core::future::Future;
use std::sync::Arc;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{AnswerOwned, ApprovalOwned, Authority, OutcomeOwned};
use sw_api::sw_data_api::{
    CellKindOwned, ColumnNameOwned, ColumnRoleOwned, Data as _, DataError, DiskError, EntryChangeOwned, ImportAsOwned, ImportFromOwned,
    NewColumnOwned, NewDatasetOwned, NewImportOwned, NewPartOwned, NewShapeOwned, PartContentOwned, PathError,
};
use sw_commands::Served;
use sw_data::seen::Lying;
use sw_exports_api::Exports as _;
use sw_session_api::{FilePathOwned, JobStateOwned, Project as _, Session as _};
use sw_settings::project_keys::Base;
use sw_settings::{DataAsk, Settings};
use wire_weaver::call::ErrorKind;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count};

pub(crate) fn over(part: NewPartOwned) -> NewPartOwned {
    NewPartOwned { replace: true, ..part }
}

fn of_bytes(to: &str, at: u64, content: Vec<u8>, is_last: bool) -> NewPartOwned {
    let content = PartContentOwned::Bytes(MaxLen::new(content).expect("short"));
    NewPartOwned { content, ..part(to, at, "", is_last) }
}

/// Asks above `ask_above`, and keeps `keep` free.
fn use_limits(bench: &Bench, ask_above: u64, keep: u64) {
    let mut settings = Settings::default();
    settings.data.ask_above = Bytes::new(ask_above);
    settings.data.keep_free = Bytes::new(keep);
    bench.commands.use_settings(Base::new(settings, &[]));
}

/// The project of `bench` on disk, where `free` bytes are left.
async fn save(bench: &Bench, free: u64) {
    let saved = crate::project::at(&bench.root.path().join("one.wwt"));
    bench.served.session().project().save_as(&Bench::person(), saved).await.expect("saved");
    bench.commands.answer_disk_left(Count::new(free));
}

/// What the agent's `call` came to that asks the person, who sees `meanwhile` happen and then says yes; with what they saw.
pub(crate) async fn let_after<T, C>(
    bench: &Bench,
    call: impl FnOnce(Arc<Served>) -> C,
    meanwhile: impl Future<Output = ()>,
) -> (ApprovalOwned, T)
where
    T: Send + 'static,
    C: Future<Output = T> + Send + 'static,
{
    let call = tokio::spawn(call(Arc::clone(&bench.served)));
    let approval = bench.pending().await.remove(0);
    meanwhile.await;
    bench
        .served
        .actors()
        .answer(&Bench::person(), approval.id, AnswerOwned::Once)
        .await
        .expect("answered");
    (approval, call.await.expect("the task ends"))
}

pub(crate) async fn nothing() {}

/// The bytes of a file that is there, as text.
fn on_disk(file: &std::path::Path) -> String {
    std::fs::read_to_string(file).expect("readable")
}

#[tokio::test(start_paused = true)]
async fn the_first_part_of_a_file_says_for_all_whether_it_replaces() {
    let bench = Bench::on_files();
    use_asks(&bench, &[DataAsk::Remove], false);
    let (data, agent) = (bench.served.data(), Bench::agent());
    put(&bench, &Bench::person(), NOTES, "theirs").await;
    data.put_file(&agent, over(part(NOTES, 0, "the ", false))).await.expect("nothing is replaced yet");
    let last = data.put_file(&agent, part(NOTES, 4, "agent's", true)).await;
    assert_eq!(api_error(last), DataError::Disk { why: DiskError::OtherReplace });
    assert_eq!(read(&bench, &agent, NOTES).await.expect("readable"), "theirs");
    let last = async |served: Arc<Served>| served.data().put_file(&Bench::agent(), over(part(NOTES, 4, "agent's", true))).await;
    let (asked, done) = let_after(&bench, last, nothing()).await;
    assert_eq!(asked.path.as_str(), "data.put_file");
    done.expect("the person let it");
    assert_eq!(read(&bench, &agent, NOTES).await.expect("readable"), "the agent's");
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_take_a_file_out_is_for_the_bytes_it_was_asked_for() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    put(&bench, &agent, "files/CLAUDE.md", "one").await;
    let out = projects(&bench).join("CLAUDE.md");
    let call = async |served: Arc<Served>| served.data().take_out(&Bench::agent(), take(&["files/CLAUDE.md"], "CLAUDE.md", false)).await;
    let swap = async {
        let other = over(part("files/CLAUDE.md", 0, "another", true));
        data.put_file(&agent, other).await.expect("its own file");
    };
    let (asked, job) = let_after(&bench, call, swap).await;
    let real = out.parent().expect("a folder").canonicalize().expect("there").join("CLAUDE.md");
    let says = format!("wants to write \"CLAUDE.md\" to this PC's disk: 3 bytes, version 1, to \"{}\"", real.display());
    assert_eq!(asked.says.as_str(), says);
    assert_eq!(api_error(job), DataError::Path { why: PathError::Changed });
    assert!(!out.exists());

    let (asked, job) = let_after(&bench, call, nothing()).await;
    assert!(asked.says.contains("7 bytes, version 2"), "{}", asked.says.as_str());
    assert_eq!(bench.ended(job.expect("let")).await, JobStateOwned::Done);
    assert_eq!(on_disk(&out), "another");
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_remove_is_for_the_entries_it_was_asked_for() {
    let bench = Bench::on_files();
    use_asks(&bench, &[DataAsk::Remove], false);
    let person = Bench::person();
    put(&bench, &person, "files/tmp/one", "1").await;
    let call = async |served: Arc<Served>| {
        let paths = MaxLen::new(vec![path("files/tmp")]).expect("one");
        served.data().remove(&Bench::agent(), paths).await
    };
    let (asked, removed) = let_after(&bench, call, put(&bench, &person, "files/tmp/new", "2")).await;
    assert_eq!(asked.says.as_str(), "wants to remove \"tmp\", which you put in: 1 entry");
    assert_eq!(api_error(removed), DataError::Path { why: PathError::Changed });
    assert_eq!(read(&bench, &person, "files/tmp/one").await.expect("readable"), "1");
    let (asked, removed) = let_after(&bench, call, nothing()).await;
    assert_eq!(asked.says.as_str(), "wants to remove \"tmp\", which you put in: 2 entries");
    removed.expect("as it was shown");
    assert_eq!(
        api_error(read(&bench, &person, "files/tmp/new").await),
        DataError::Path { why: PathError::NothingThere }
    );
}

#[tokio::test(start_paused = true)]
async fn the_size_of_a_part_is_that_of_its_bytes_whatever_their_kind() {
    let bench = Bench::on_files();
    use_limits(&bench, 6, 0);
    let (data, agent) = (bench.served.data(), Bench::agent());
    data.put_file(&agent, of_bytes("files/six", 0, vec![200; 6], true))
        .await
        .expect("6 bytes are not above 6");
    data.put_file(&agent, part("files/text", 0, "123456", true)).await.expect("nor as a text");
    for (to, content) in [
        ("files/a", PartContentOwned::Bytes(MaxLen::new(vec![200; 7]).expect("short"))),
        ("files/b", PartContentOwned::Text(MaxLen::new("1234567".to_owned()).expect("short"))),
    ] {
        let part = NewPartOwned { content, ..part(to, 0, "", true) };
        let call = async move |served: Arc<Served>| served.data().put_file(&Bench::agent(), part).await;
        let (asked, done) = let_after(&bench, call, nothing()).await;
        assert_eq!(asked.says.as_str(), format!("wants to put in \"{}\": 7 bytes, more than 6 bytes", &to[6..]));
        done.expect("let");
    }
}

#[tokio::test(start_paused = true)]
async fn files_begun_and_not_finished_count_as_large_ones() {
    let bench = Bench::on_files();
    use_limits(&bench, 6, 0);
    let (data, agent) = (bench.served.data(), Bench::agent());
    data.put_file(&agent, part(NOTES, 0, "1234", false)).await.expect("begun");
    data.put_file(&agent, part(NOTES, 0, "12", false)).await.expect("begun again");
    let call = async |served: Arc<Served>| served.data().put_file(&Bench::agent(), part(NOTES, 2, "3", false)).await;
    let (asked, done) = let_after(&bench, call, nothing()).await;
    let says = "wants to put in \"notes.md\": 3 bytes so far, its whole size not said, after 4 bytes it began and did not finish, more than 6 bytes";
    assert_eq!(asked.says.as_str(), says);
    done.expect("let");
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_again_for_a_file_of_no_known_size_that_goes_into_the_room_to_keep() {
    let bench = Bench::on_files();
    use_limits(&bench, 1000, 100);
    save(&bench, 102).await;
    let (data, agent) = (bench.served.data(), Bench::agent());
    data.put_file(&agent, part("files/fits", 0, "12", true)).await.expect("100 bytes stay free");
    let call = async |served: Arc<Served>| served.data().put_file(&Bench::agent(), part(NOTES, 0, "123", false)).await;
    let (asked, done) = let_after(&bench, call, nothing()).await;
    let says = "wants to put in \"notes.md\": 3 bytes so far, its whole size not said, which leaves less than 100 bytes free on the \
                drive; a yes lets it take half of what is left";
    assert_eq!(asked.says.as_str(), says);
    done.expect("let");
    data.put_file(&agent, part(NOTES, 3, "456", false))
        .await
        .expect("nobody is asked again below half of the 102 bytes");
    let call = async |served: Arc<Served>| served.data().put_file(&Bench::agent(), part(NOTES, 6, &"7".repeat(50), true)).await;
    let (asked, done) = let_after(&bench, call, nothing()).await;
    let says = "wants to put in \"notes.md\": 56 bytes, which leaves less than 100 bytes free on the drive";
    assert_eq!(asked.says.as_str(), says);
    done.expect("let");
    bench.commands.answer_disk_left(Count::new(2));
    let full = data.put_file(&agent, part("files/more", 0, "123", true)).await;
    let keep = Bytes::new(100);
    assert_eq!(
        api_error(full),
        DataError::Disk { why: DiskError::NoRoom { keep } },
        "nobody is asked for room that is not there"
    );
}

#[tokio::test(start_paused = true)]
async fn a_file_of_a_size_that_is_said_asks_once_and_keeps_to_it() {
    let bench = Bench::on_files();
    use_limits(&bench, 60, 100);
    save(&bench, 120).await;
    let (data, agent) = (bench.served.data(), Bench::agent());
    let of_80 = |at, content: &str, is_last| NewPartOwned { whole: Some(Bytes::new(80)), ..part(NOTES, at, content, is_last) };
    let call = async move |served: Arc<Served>| served.data().put_file(&Bench::agent(), of_80(0, "123", false)).await;
    let (asked, done) = let_after(&bench, call, nothing()).await;
    let says = "wants to put in \"notes.md\": 80 bytes, more than 60 bytes, which leaves less than 100 bytes free on the drive";
    assert_eq!(asked.says.as_str(), says);
    done.expect("let");
    bench.commands.answer_disk_left(Count::new(90));
    let more = data.put_file(&agent, part(NOTES, 3, &"4".repeat(78), true)).await;
    assert_eq!(api_error(more), DataError::Disk { why: DiskError::OtherSize });
    data.put_file(&agent, part(NOTES, 3, &"4".repeat(77), true)).await.expect("nobody is asked again");
    assert_eq!(read(&bench, &agent, NOTES).await.expect("readable").len(), 80);
}

#[tokio::test(start_paused = true)]
async fn files_that_are_open_count_together_and_a_yes_counts_for_them() {
    let bench = Bench::on_files();
    use_limits(&bench, 100, 0);
    let (data, agent) = (bench.served.data(), Bench::agent());
    let x = |n: usize| "x".repeat(n);
    data.put_file(&agent, part("files/a", 0, &x(60), false)).await.expect("begun");
    let call = async |served: Arc<Served>| served.data().put_file(&Bench::agent(), part("files/b", 0, &"x".repeat(90), false)).await;
    let (asked, done) = let_after(&bench, call, nothing()).await;
    let says = "wants to put in \"b\": 90 bytes so far, its whole size not said, after 60 bytes it began and did not finish, more \
                than 100 bytes";
    assert_eq!(asked.says.as_str(), says);
    done.expect("let");
    data.put_file(&agent, part("files/b", 90, &x(90), false)).await.expect("all of it is let");
    data.put_file(&agent, part("files/a", 60, &x(30), false))
        .await
        .expect("what was asked about counts no more");
}

#[tokio::test(start_paused = true)]
async fn what_one_caller_gives_up_asks_nothing_of_another() {
    let bench = Bench::on_files();
    use_limits(&bench, 100, 0);
    let data = bench.served.data();
    for _ in 0..2 {
        let large = part("files/theirs", 0, &"x".repeat(101), false);
        data.put_file(&Bench::person(), large).await.expect("a person's");
    }
    data.put_file(&Bench::agent(), part("files/one", 0, "1", true))
        .await
        .expect("the agent gave up nothing");
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_take_a_file_out_is_for_the_place_as_it_was_shown() {
    let bench = Bench::on_files();
    put(&bench, &Bench::agent(), "files/CLAUDE.md", "text").await;
    std::fs::create_dir_all(projects(&bench)).expect("a folder");
    let file = projects(&bench).join("CLAUDE.md");
    let call = async |served: Arc<Served>| served.data().take_out(&Bench::agent(), take(&["files/CLAUDE.md"], "CLAUDE.md", true)).await;
    let write = async { std::fs::write(&file, "theirs").expect("written") };
    let (asked, job) = let_after(&bench, call, write).await;
    assert!(!asked.says.contains("over the file"), "{}", asked.says.as_str());
    assert_eq!(api_error(job), DataError::Path { why: PathError::Changed });
    assert_eq!(on_disk(&file), "theirs");
    let (asked, job) = let_after(&bench, call, nothing()).await;
    assert!(asked.says.ends_with("over the file there"), "{}", asked.says.as_str());
    assert_eq!(bench.ended(job.expect("let")).await, JobStateOwned::Done);
    assert_eq!(on_disk(&file), "text");
}

#[tokio::test(start_paused = true)]
async fn a_project_that_comes_to_the_place_of_a_file_stays() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    put(&bench, &agent, NOTES, "no project").await;
    std::fs::create_dir_all(projects(&bench)).expect("a folder");
    let file = projects(&bench).join("new.wwt");
    let made = file.clone();
    // asked for once the place was looked at, before the file is written
    bench.commands.use_drives(move |_folder| std::fs::write(&made, "a project").map(|()| 1 << 50));
    let job = data.take_out(&agent, take(&[NOTES], "new.wwt", true)).await.expect("nothing is there yet");
    assert!(matches!(bench.ended(job).await, JobStateOwned::Failed { .. }));
    assert_eq!(on_disk(&file), "a project");
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_replace_or_change_an_entry_is_for_the_version_there() {
    let bench = Bench::on_files();
    use_asks(&bench, &[DataAsk::Remove], false);
    let (data, person) = (bench.served.data(), Bench::person());
    put(&bench, &person, NOTES, "old").await;
    let newer = async |text: &str| {
        data.put_file(&person, over(part(NOTES, 0, text, true))).await.expect("their own");
    };
    let changed = DataError::Path { why: PathError::Changed };

    let call = async |served: Arc<Served>| served.data().put_file(&Bench::agent(), over(part(NOTES, 0, "agent's", true))).await;
    let (asked, done) = let_after(&bench, call, newer("newer")).await;
    assert_eq!(asked.says.as_str(), "wants to replace \"notes.md\", which you put in");
    assert_eq!(api_error(done), changed);

    let moved = || EntryChangeOwned {
        path: Some(path("files/b")),
        note: None,
        conditions: None,
        limits: None,
    };
    let call = async move |served: Arc<Served>| served.data().set(&Bench::agent(), path(NOTES), moved()).await;
    let (_, done) = let_after(&bench, call, newer("newer still")).await;
    assert_eq!(api_error(done), changed);

    let all = data.versions(&person, path(NOTES), None).await.expect("three");
    let first = all.versions.last().expect("the oldest").version;
    let call = async move |served: Arc<Served>| served.data().go_back(&Bench::agent(), path(NOTES), first).await;
    let (_, done) = let_after(&bench, call, newer("the newest")).await;
    assert_eq!(api_error(done), changed);
    assert_eq!(read(&bench, &person, NOTES).await.expect("readable"), "the newest");

    let (_, done) = let_after(&bench, call, nothing()).await;
    done.expect("as it was shown");
    assert_eq!(read(&bench, &person, NOTES).await.expect("readable"), "old");
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_change_a_setting_is_for_the_value_there() {
    let bench = Bench::on_files();
    use_asks(&bench, &[DataAsk::Remove], false);
    let person = Bench::person();
    let key = || MaxLen::new("timeline.fold_lanes".to_owned()).expect("a short key");
    let to = |value: &str| Some(MaxLen::new(value.to_owned()).expect("a short value"));
    let set = async |value| bench.served.data().set_setting(&person, key(), value).await.expect("their own");
    let at_path = "settings/timeline.fold_lanes";
    let seen = || Lying::at(bench.commands.captures().store(), &[at_path]).mark;
    for value in [Some("true"), None] {
        set(to("true")).await;
        let call = || {
            let (key, value) = (key(), value.and_then(to));
            async move |served: Arc<Served>| served.data().set_setting(&Bench::agent(), key, value).await
        };
        let (asked, done) = let_after(&bench, call(), set(to("false"))).await;
        assert_eq!(asked.says.as_str(), "wants to replace \"timeline.fold_lanes\", which you put in");
        assert_eq!(api_error(done), DataError::Path { why: PathError::Changed });
        let theirs = seen();
        let (_, done) = let_after(&bench, call(), nothing()).await;
        done.expect("as it was shown");
        assert_ne!(seen(), theirs);
    }
}

#[tokio::test(start_paused = true)]
async fn a_yes_to_keep_export_settings_is_for_those_there() {
    let bench = Bench::on_files();
    use_asks(&bench, &[DataAsk::Remove], false);
    let session = bench.served.session();
    let (person, exports) = (Bench::person(), session.exports());
    let of = |level: u8| MaxLen::new(format!(r#"{{"org.example.parquet":{{"level":{level}}}}}"#)).expect("short");
    let keep = async |level| exports.set_project_settings(&person, of(level)).await.expect("their own");
    let kept = async || exports.defaults(&person).await.expect("read").project;
    keep(1).await;
    let call = |settings| {
        async move |served: Arc<Served>| {
            let done = served.session().exports().set_project_settings(&Bench::agent(), settings).await;
            done.map_err(|error| error.to_string())
        }
    };
    let why = DataError::Path { why: PathError::Changed }.to_string();
    let is_changed = |done: Result<(), String>| done.is_err_and(|error| error.contains(&why));
    let (asked, done) = let_after(&bench, call(of(2)), keep(3)).await;
    assert_eq!(asked.says.as_str(), "wants to replace \"exports.groups\", which you put in");
    assert!(is_changed(done));
    assert_eq!(kept().await, of(3));
    let (_, done) = let_after(&bench, call(MaxLen::default()), keep(4)).await;
    assert!(is_changed(done), "taking them out is a change too");
    let (_, done) = let_after(&bench, call(of(2)), nothing()).await;
    done.expect("as it was shown");
    assert_eq!(kept().await, of(2));
}

#[tokio::test(start_paused = true)]
async fn an_import_replaces_only_what_lay_there_as_it_was_let() {
    let bench = Bench::on_files();
    bench.commands.use_importer(sw_data::import::Importer::in_place());
    use_asks(&bench, &[DataAsk::Remove], false);
    let person = Bench::person();
    put(&bench, &person, NOTES, "old").await;
    let new = |becomes, to: &str| NewImportOwned {
        from: ImportFromOwned::Text(MaxLen::new("a,b\n1,2\n".to_owned()).expect("short")),
        becomes,
        path: path(to),
        conditions: MaxLen::default(),
        note: MaxLen::default(),
        replace: true,
    };
    let call = async move |served: Arc<Served>| served.data().import(&Bench::agent(), new(ImportAsOwned::File, NOTES)).await;
    let swap = async {
        bench.served.data().put_file(&person, over(part(NOTES, 0, "newer", true))).await.expect("their own");
    };
    let (asked, job) = let_after(&bench, call, swap).await;
    assert_eq!(asked.says.as_str(), "wants to replace \"notes.md\", which you put in");
    assert_eq!(api_error(job), DataError::Path { why: PathError::Changed });
    let (_, job) = let_after(&bench, call, nothing()).await;
    assert_eq!(bench.ended(job.expect("let")).await, JobStateOwned::Done);
    assert_eq!(read(&bench, &person, NOTES).await.expect("readable"), "a,b\n1,2\n");
    for _ in 0..2 {
        let table = new(ImportAsOwned::Table(None), "data/a");
        let job = bench.served.data().import(&Bench::agent(), table).await.expect("its own is replaced unasked");
        assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    }
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_for_an_import_that_goes_into_the_room_to_keep() {
    let bench = Bench::on_files();
    bench.commands.use_importer(sw_data::import::Importer::in_place());
    use_limits(&bench, 1000, 100);
    save(&bench, 102).await;
    let imports = sw_paths::Folders::under(bench.root.path().to_owned()).imports();
    std::fs::create_dir_all(&imports).expect("a folder");
    std::fs::write(imports.join("notes.txt"), "text").expect("written");
    let new = NewImportOwned {
        from: ImportFromOwned::Disk(FilePathOwned(MaxLen::new("notes.txt".to_owned()).expect("short"))),
        becomes: ImportAsOwned::File,
        path: path(NOTES),
        conditions: MaxLen::default(),
        note: MaxLen::default(),
        replace: false,
    };
    let call = async move |served: Arc<Served>| served.data().import(&Bench::agent(), new).await;
    let (asked, job) = let_after(&bench, call, nothing()).await;
    let says = "wants to put in \"notes.md\": 4 bytes, which leaves less than 100 bytes free on the drive";
    assert_eq!(asked.says.as_str(), says);
    assert_eq!(bench.ended(job.expect("let")).await, JobStateOwned::Done);
    assert_eq!(read(&bench, &Bench::agent(), NOTES).await.expect("readable"), "text");
}

#[tokio::test(start_paused = true)]
async fn many_files_at_once_leave_a_place_for_the_person() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    let mut begun = 0;
    while data.put_file(&agent, part(&format!("files/{begun}"), 0, "x", false)).await.is_ok() {
        begun += 1;
    }
    assert_eq!(begun, sw_data::files::PUTS_OF_ONE_MAX);
    put(&bench, &Bench::person(), NOTES, "theirs").await;
}

#[tokio::test(start_paused = true)]
async fn several_files_never_go_into_the_place_of_one() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    for name in ["files/a", "files/b"] {
        put(&bench, &agent, name, name).await;
    }
    std::fs::create_dir_all(projects(&bench)).expect("a folder");
    let file = projects(&bench).join("out.txt");
    std::fs::write(&file, "old").expect("written");
    for replace in [false, true] {
        let out = data.take_out(&agent, take(&["files/a", "files/b"], "out.txt", replace)).await;
        assert_eq!(api_error(out), DataError::Disk { why: DiskError::Exists });
    }
    assert_eq!(on_disk(&file), "old");
}

#[tokio::test(start_paused = true)]
async fn what_is_taken_out_leaves_the_room_to_keep_on_its_drive() {
    let bench = Bench::on_files();
    use_limits(&bench, 1000, 100);
    bench.commands.use_drives(|_folder| Ok(103));
    let (data, agent, person) = (bench.served.data(), Bench::agent(), Bench::person());
    put(&bench, &agent, NOTES, "text").await;
    let out = data.take_out(&agent, take(&[NOTES], "out.md", false)).await;
    let keep = Bytes::new(100);
    assert_eq!(api_error(out), DataError::Disk { why: DiskError::NoRoom { keep } });
    let job = data.take_out(&person, take(&[NOTES], "out.md", false)).await.expect("it fits");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    bench.commands.use_drives(|_folder| Ok(3));
    let out = data.take_out(&person, take(&[NOTES], "more.md", false)).await;
    assert!(
        matches!(api_error(out), DataError::Disk { why: DiskError::NoRoom { .. } }),
        "4 bytes do not fit into 3"
    );
}

#[tokio::test(start_paused = true)]
async fn files_taken_out_are_an_act_as_the_job_ends() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    put(&bench, &agent, NOTES, "text").await;
    let before = bench.acts().await.len();
    let job = data.take_out(&agent, take(&[NOTES], "out.md", false)).await.expect("a job");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done);
    let acts = bench.acts().await.split_off(before);
    let act = acts.iter().find(|act| act.args.as_str() == r#"{"to":"out.md","entries":1}"#);
    let act = act.unwrap_or_else(|| panic!("an act of the job: {acts:?}"));
    assert_eq!(
        (act.actor, act.path.as_str(), &act.outcome),
        (Bench::agent_id(), "data.take_out", &OutcomeOwned::Ok)
    );
    assert_eq!(act.via, Authority::Policy);
}

#[tokio::test(start_paused = true)]
async fn a_name_that_is_not_read_as_it_is_makes_no_file_and_no_table() {
    let bench = Bench::on_files();
    let (data, agent) = (bench.served.data(), Bench::agent());
    put(&bench, &agent, NOTES, "text").await;
    let make = |to: &str, column: &str| NewDatasetOwned {
        path: path(to),
        shape: NewShapeOwned::Table {
            columns: MaxLen::new(vec![NewColumnOwned {
                name: ColumnNameOwned(MaxLen::new(column.to_owned()).expect("short")),
                unit: MaxLen::new("V".to_owned()).expect("short"),
                kind: CellKindOwned::Number,
                role: ColumnRoleOwned::Measured,
            }])
            .expect("one"),
        },
        conditions: MaxLen::default(),
        note: MaxLen::default(),
        replace: false,
    };
    let table = data.create(&agent, make("data/a\u{202e}b", "gain")).await;
    assert_eq!(api_error(table), DataError::Path { why: PathError::Malformed });
    assert!(matches!(
        api_error(data.create(&agent, make("data/a", "ga\u{3164}in")).await),
        DataError::Table { .. }
    ));
    data.create(&agent, make("data/a", "gain")).await.expect("made");
    let hidden = data.put_file(&agent, part("files/a\u{3164}b", 0, "x", true)).await;
    assert_eq!(api_error(hidden), DataError::Path { why: PathError::Malformed });
    let change = EntryChangeOwned {
        path: Some(path("files/a\u{202e}b")),
        note: None,
        conditions: None,
        limits: None,
    };
    assert_eq!(
        api_error(data.set(&agent, path(NOTES), change).await),
        DataError::Path { why: PathError::Malformed }
    );
    let to = "photo\u{202e}gpj.exe";
    let out = data.take_out(&agent, take(&[NOTES], to, false)).await;
    assert_eq!(out.expect_err("refused").kind(), Some(ErrorKind::Denied));
    assert!(!projects(&bench).join(to).exists());
}

#[tokio::test(start_paused = true)]
async fn what_the_app_keeps_for_itself_is_no_place_for_an_agents_file() {
    let refused: [fn(&sw_paths::Folders) -> std::path::PathBuf; 5] = [
        |folders| folders.agents(),
        |folders| folders.sources(),
        |folders| folders.root().join("notes.md"),
        |folders| folders.saved_layouts().join("x.json"),
        |folders| folders.projects().join("ScopeWright.TOML"),
    ];
    let bench = async || {
        let bench = Bench::on_files();
        use_asks(&bench, &[], true);
        put(&bench, &Bench::agent(), NOTES, "[agents]").await;
        bench
    };
    // a refused call is denied for a while, so each has a bench of its own
    for to in refused {
        let bench = bench().await;
        let to = to(&sw_paths::Folders::under(bench.root.path().to_owned()));
        let out = bench
            .served
            .data()
            .take_out(&Bench::agent(), take(&[NOTES], to.to_str().expect("a text"), true))
            .await;
        assert_eq!(out.expect_err("refused").kind(), Some(ErrorKind::Denied), "{to:?}");
        assert!(!std::fs::read_to_string(&to).is_ok_and(|text| text == "[agents]"), "{to:?}");
    }
    let bench = bench().await;
    // inside the folder of projects: the folders around the bench may be hidden on this PC
    let to = projects(&bench).join("notes.md");
    let job = bench
        .served
        .data()
        .take_out(&Bench::agent(), take(&[NOTES], to.to_str().expect("a text"), false))
        .await;
    assert_eq!(bench.ended(job.expect("a place among the projects")).await, JobStateOwned::Done);
    assert_eq!(on_disk(&to), "[agents]");
}
