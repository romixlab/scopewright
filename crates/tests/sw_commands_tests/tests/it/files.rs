//! Files opened by their extension through the gate (FILE-3): a project, a sound, and what else is refused; an
//! agent's paths as far as the setting `agents.read_anywhere` reaches (AI-9).

use crate::Bench;
use crate::onto::listed;
use crate::project::reach;
use crate::session::{cycle, refused};
use crate::sound::{clip, path};
use sw_api::Scopewright as _;
use sw_api_types::{SessionTime, TapeRun};
use sw_session_api::{FileOpened, FileTimeSource, Project as _, RunDate, RunKind, Session as _, SessionError, Spill, Tapes as _};
use sw_sound_testkit::Clip;
use ww_si::Nanos;

/// Opens the sound `file` into the bench's session at `at`, asking before a spill, and lets it be read.
pub(crate) async fn sound(bench: &Bench, file: &str, at: Option<SessionTime>) -> TapeRun {
    let reply = bench.served.session().tapes().open_file(&Bench::person(), path(file), at, Spill::Ask).await;
    let FileOpened::Sound(opened) = reply.expect("opened") else {
        panic!("a sound, read at once")
    };
    bench.read(opened).await
}

/// A sound opens at the time asked, and a plain one without a time starts now.
#[tokio::test(start_paused = true)]
async fn a_sound_file_opens_where_it_was_asked() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("ice.WAV");
    clip(&file);
    let file = file.to_str().expect("text");
    let at = SessionTime::new(Nanos::new(5_000_000_000));
    let opened = sound(&bench, file, Some(at)).await;
    let tapes = session.tapes().list(&cx).await.expect("the tapes");
    let run = tapes.first().and_then(|tape| tape.runs.first()).expect("the file's run");
    assert_eq!((run.run, run.kind, run.start), (opened.run, RunKind::File, at));
    sound(&bench, file, None).await;
    let tapes = session.tapes().list(&cx).await.expect("the tapes");
    let starts: Vec<_> = tapes.first().expect("tape 1").runs.iter().map(|run| run.start.raw()).collect();
    assert!(
        starts.contains(&0),
        "a plain file without a time starts now, which is 0 on a paused clock: {starts:?}"
    );
}

/// A Broadcast WAV without a time asked starts where its `bext` chunk says; a time asked wins.
#[tokio::test(start_paused = true)]
async fn a_broadcast_wav_starts_at_the_time_it_says() {
    let bench = Bench::new();
    let session = bench.served.session();
    let cx = Bench::person();
    let file = bench.root.path().join("take.wav");
    let samples: Vec<i64> = (0..1920).map(|k| k * 8).collect();
    Clip { rate: 192_000, bytes: 2 }.bwf(&file, &samples, ("2026-12-17", "13:25:00")).expect("written");
    let file = file.to_str().expect("text");
    let made = sound(&bench, file, None).await;
    let tapes = session.tapes().list(&cx).await.expect("the tapes");
    let start = tapes.first().and_then(|tape| tape.runs.first()).expect("the run").start;
    // The bench's session starts 2026-12-17 00:00 UTC.
    assert_eq!(start.raw(), (13 * 3600 + 25 * 60) * 1_000_000_000, "13:25 on the day the session started");
    let dated = Some(RunDate::File(FileTimeSource::Bext));
    assert_eq!(listed(&bench, made.run).await.dated, dated, "dated by its bext chunk");
    let at = SessionTime::new(Nanos::new(1_000_000_000));
    let asked = sound(&bench, file, Some(at)).await;
    assert_eq!(listed(&bench, asked.run).await.dated, None, "a time asked dates nothing");
    let tapes = session.tapes().list(&cx).await.expect("the tapes");
    let starts: Vec<_> = tapes.first().expect("tape 1").runs.iter().map(|run| run.start).collect();
    assert!(starts.contains(&at), "the time asked wins: {starts:?}");
}

/// A project opens in a session of its own; any other extension is refused with what opens.
#[tokio::test(start_paused = true)]
async fn a_project_opens_and_another_extension_is_refused() {
    let kept = tempfile::tempdir().expect("a folder");
    let file = kept.path().join("bench.wwt");
    let file_text = file.to_str().expect("text");
    {
        let bench = Bench::on_files();
        let session = bench.served.session();
        let cx = Bench::person();
        cycle(&bench).await;
        session.project().save_as(&cx, crate::project::at(&file)).await.expect("saved");
    }
    let bench = Bench::on_files();
    let session = bench.served.session();
    let cx = Bench::person();
    let FileOpened::Project(id) = session.tapes().open_file(&cx, path(file_text), None, Spill::Ask).await.expect("opened") else {
        panic!("a project")
    };
    assert_eq!(session.current(&cx).await.expect("bound").id, id, "the caller is bound to it");
    let notes = kept.path().join("notes.txt");
    std::fs::write(&notes, "x").expect("written");
    let reply = session.tapes().open_file(&cx, path(notes.to_str().expect("text")), None, Spill::Ask).await;
    assert_eq!(refused(reply), Some(SessionError::NotOpenable));
    assert!(SessionError::NotOpenable.to_string().contains(".wwt"), "the refusal names what opens");
}

/// An agent opens a file anywhere the user can read while `agents.read_anywhere` is on, as it is by default.
#[tokio::test(start_paused = true)]
async fn an_agent_opens_a_file_anywhere_by_default() {
    let bench = Bench::on_files();
    let session = bench.served.session();
    let agent = Bench::agent();
    let outside = bench.root.path().join("ice.wav");
    clip(&outside);
    let opened = session
        .tapes()
        .open_file(&agent, path(outside.to_str().expect("text")), None, Spill::Ask)
        .await
        .expect("a sound outside");
    assert!(matches!(opened, FileOpened::Sound(_)), "opened as a sound");
}

/// Without `agents.read_anywhere`, an agent's path stays in the app's folders, for a sound and for a project.
#[tokio::test(start_paused = true)]
async fn an_agents_file_stays_in_the_apps_folders_without_read_anywhere() {
    let bench = Bench::on_files();
    reach(&bench, (false, false));
    let session = bench.served.session();
    let agent = Bench::agent();
    let outside = bench.root.path().join("ice.wav");
    clip(&outside);
    let reply = session.tapes().open_file(&agent, path(outside.to_str().expect("text")), None, Spill::Ask).await;
    assert_eq!(refused(reply), Some(SessionError::PathRefused), "a sound outside");
    let reply = session.tapes().open_file(&agent, path("../bench.wwt"), None, Spill::Ask).await;
    assert_eq!(refused(reply), Some(SessionError::PathRefused), "a project outside");
}

/// An agent's relative path to a sound is looked up in the sounds folder, then in the projects folder, however far its
/// reach goes; what lies in neither is `NotFound`.
#[tokio::test(start_paused = true)]
async fn an_agents_relative_sound_is_found_in_the_projects_folder() {
    for read_anywhere in [true, false] {
        let bench = Bench::on_files();
        reach(&bench, (read_anywhere, false));
        let folders = sw_paths::Folders::under(bench.root.path().to_owned());
        for folder in [folders.sounds(), folders.projects()] {
            std::fs::create_dir_all(folder).expect("the folder");
        }
        clip(&folders.projects().join("ice.wav"));
        let session = bench.served.session();
        for by in [Bench::agent(), crate::ended::far(&bench)] {
            let reply = session.tapes().open_file(&by, path("ice.wav"), None, Spill::Ask).await;
            let FileOpened::Sound(opened) = reply.expect("a sound beside the projects") else {
                panic!("a sound; read anywhere: {read_anywhere}")
            };
            bench.read(opened).await;
            let reply = session.tapes().open_file(&by, path("snow.wav"), None, Spill::Ask).await;
            assert_eq!(refused(reply), Some(SessionError::NotFound), "in neither folder");
        }
    }
}

/// Of two sounds of one name the one in the sounds folder opens.
#[tokio::test(start_paused = true)]
async fn an_agents_relative_sound_is_first_the_one_in_the_sounds_folder() {
    let bench = Bench::on_files();
    let folders = sw_paths::Folders::under(bench.root.path().to_owned());
    let samples: Vec<i64> = vec![0; 1920];
    for (folder, day) in [(folders.sounds(), "2026-12-17"), (folders.projects(), "2026-12-18")] {
        std::fs::create_dir_all(&folder).expect("the folder");
        let clip = Clip { rate: 192_000, bytes: 2 };
        clip.bwf(&folder.join("take.wav"), &samples, (day, "00:00:01")).expect("written");
    }
    let session = bench.served.session();
    let made = session.tapes().file_time(&Bench::agent(), path("take.wav")).await;
    let made = made.expect("a time").expect("a date");
    // The bench's session starts 2026-12-17 00:00 UTC.
    assert_eq!(made.at, SessionTime::new(Nanos::new(1_000_000_000)), "the one of the sounds folder");
}
