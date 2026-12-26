//! What an agent or a script names the file of an export program: a file of its format, and one that agents
//! follow as instructions only with a yes of the person (AI-9).

use super::{LOOK_EVERY, NEVER, SCRIPT, allowed, allowed_with, ended, files, id, row};
use crate::project::reach;
use crate::sound::path;
use crate::{AGENT, Bench};
use eventfull_module_host::{Grants, PersonsAct};
use std::time::Instant;
use sw_actors::{Connection, Trust};
use sw_actors_api::{Actors as _, ApprovalFilter};
use sw_api::Scopewright as _;
use sw_api_types::{AnswerOwned, ApprovalOwned, DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned};
use sw_session_api::{ExportWhatOwned, Exports as _, JobId, JobStateOwned, Jobs as _, Session as _, SessionError};
use wire_weaver::call::CallError;
use wire_weaver::{CallContext, ConnectionId};
use ww_api::prelude::MaxLen;

/// What the caller of `by` gets for the export of `what` as `format` of the program to the file `to`, named in the
/// question before it and at the start.
fn export(
    bench: &Bench,
    by: Connection,
    what: &ExportWhatOwned,
    (format, to): (&str, &str),
) -> impl Future<Output = Result<JobId, CallError<SessionError>>> + Send + 'static {
    let cx = CallContext::local().with_connection(ConnectionId(by.0));
    let (served, what, format, to) = (bench.served.clone(), what.clone(), id(format), path(to));
    async move {
        let session = served.session();
        let none = || MaxLen::new(String::new()).expect("none");
        let named = session.exports().targets(&cx, what.clone(), format.clone(), none(), to.clone()).await?;
        session.exports().start(&cx, what, format, none(), to, named).await
    }
}

/// A bench with the program allowed, an agent and a script of the person. Both reach no farther than the settings give, and
/// the person granted both to export unasked.
async fn with_script() -> (Bench, ExportWhatOwned) {
    let (bench, what) = allowed().await;
    let now = bench.commands.clock().now();
    let script = bench.commands.actors().join_script(SCRIPT, Connection::LOCAL, ("tidy", Trust::Every), now);
    script.expect("a script of the person");
    for by in [AGENT, SCRIPT] {
        let spec = GrantSpecOwned {
            actor: bench.commands.actors().me(by).expect("joined").id,
            device: DeviceMatchOwned::App,
            effects: Effects::PERSIST.union(Effects::JOB).union(Effects::EDIT),
            ends: GrantEnd::SessionEnd,
        };
        bench.served.actors().grant(&Bench::person(), spec).await.expect("the person grants it");
    }
    (bench, what)
}

#[tokio::test]
async fn an_agent_agrees_to_the_files_as_they_are_listed() {
    let (bench, what) = with_script().await;
    let projects = bench.root.path().join("projects");
    for by in [AGENT, SCRIPT] {
        let name = format!("tones{}", by.0);
        for times in ["new", "written over"] {
            let job = export(&bench, by, &what, ("pair", &name)).await.expect("in the projects folder");
            assert_eq!(ended(&bench, job).await, JobStateOwned::Done, "{by:?} {times}");
        }
        for file in [format!("{name}.txt"), format!("{name}_2.txt")] {
            assert!(projects.join(&file).is_file(), "{file}");
        }
    }
}

#[tokio::test]
async fn an_agent_and_a_script_name_a_file_of_the_programs_format_alone() {
    let (bench, what) = with_script().await;
    let projects = bench.root.path().join("projects");
    for by in [AGENT, SCRIPT] {
        for name in ["CLAUDE.md", ".hidden", ".hidden.txt", ".kept/tones.txt"] {
            let refused = export(&bench, by, &what, ("honest", name)).await;
            assert!(matches!(refused, Err(CallError::Common(_))), "an invalid argument, {by:?} {name}: {refused:?}");
        }
        let job = export(&bench, by, &what, ("honest", &format!("tones{}", by.0)))
            .await
            .expect("a name of its format");
        assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    }
    let mut left = files(&projects);
    left.retain(|name| name.starts_with('.') || name.to_lowercase().ends_with(".md"));
    assert_eq!(left, Vec::<String>::new());
    for by in [AGENT, SCRIPT] {
        assert!(projects.join(format!("tones{}.txt", by.0)).is_file(), "{by:?}");
    }
}

/// The one approval that waits, once there is one, before `call` ends.
async fn asked<T>(bench: &Bench, call: &tokio::task::JoinHandle<T>) -> ApprovalOwned {
    let begun = Instant::now();
    loop {
        let filter = ApprovalFilter { actor: None, pending: true };
        let pending = bench.served.actors().approvals(&Bench::person(), filter).await.expect("readable");
        if let [approval] = pending.as_slice() {
            return approval.clone();
        }
        assert!(!call.is_finished(), "nobody was asked");
        assert!(begun.elapsed() < NEVER, "neither asked nor answered");
        tokio::time::sleep(LOOK_EVERY).await;
    }
}

/// The export of the Markdown of the program to `to` by the caller of `by`, and what the person is asked about it.
async fn asked_for(bench: &Bench, by: Connection, what: &ExportWhatOwned, to: &str) -> (Started, ApprovalOwned) {
    let call = tokio::spawn(export(bench, by, what, ("notes", to)));
    let approval = asked(bench, &call).await;
    (call, approval)
}

/// An export that was asked for.
type Started = tokio::task::JoinHandle<Result<JobId, CallError<SessionError>>>;

async fn answer(bench: &Bench, approval: &ApprovalOwned, answer: AnswerOwned) {
    let answered = bench.served.actors().answer(&Bench::person(), approval.id, answer).await;
    answered.expect("it waits for an answer");
}

fn no() -> AnswerOwned {
    AnswerOwned::Refuse { why: MaxLen::new(String::new()).expect("none") }
}

#[tokio::test]
async fn a_file_agents_follow_asks_each_time_and_other_markdown_does_not() {
    let (bench, what) = with_script().await;
    reach(&bench, (true, true));
    let projects = bench.root.path().join("projects");
    for by in [AGENT, SCRIPT] {
        let notes = format!("notes{}.md", by.0);
        let job = export(&bench, by, &what, ("notes", &notes)).await.expect("unasked");
        assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
        assert!(projects.join(&notes).is_file(), "{by:?}");

        // the second is asked about too, as no grant covers it
        for name in ["claude.md", "CLAUDE"] {
            let (call, approval) = asked_for(&bench, by, &what, name).await;
            let whole = projects.canonicalize().expect("there").join(name).with_extension("md");
            let shown: Vec<&str> = approval.instructions.iter().map(|file| file.0.as_str()).collect();
            assert_eq!(shown, [whole.to_str().expect("text")], "{by:?}");
            assert_eq!(approval.grants, None);
            answer(&bench, &approval, AnswerOwned::Once).await;
            let job = call.await.expect("no panic").expect("the person said yes");
            assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
            std::fs::remove_file(&whole).expect("it was written");
        }
        let (call, approval) = asked_for(&bench, by, &what, "agents.md").await;
        answer(&bench, &approval, no()).await;
        let refused = call.await.expect("no panic");
        assert!(matches!(refused, Err(CallError::Denied(_))), "{by:?}: {refused:?}");
        assert!(!projects.join("agents.md").exists(), "a No writes nothing");
    }
    let job = export(&bench, Connection::LOCAL, &what, ("notes", "CLAUDE")).await.expect("a person is not asked");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
}

/// An agent on another PC gets no format of a program, before anybody is asked: not its preview, its files nor the export.
#[tokio::test]
async fn an_agent_on_another_pc_starts_no_program() {
    for network in [false, true] {
        let (bench, what) = allowed_with(Grants { unprotected: true, network, ..Grants::default() }).await;
        let far = crate::ended::far(&bench);
        let session = bench.served.session();
        let none = || MaxLen::new(String::new()).expect("none");
        let (format, to) = (id("honest"), path("tones"));
        let preview = session.exports().preview(&far, what.clone(), format.clone(), none()).await.err();
        let targets = session.exports().targets(&far, what.clone(), format.clone(), none(), to.clone()).await.err();
        let files = MaxLen::new(Vec::new()).expect("none");
        let start = session.exports().start(&far, what.clone(), format, none(), to, files).await.err();
        for refused in [preview, targets, start] {
            let Some(CallError::Denied(Some(why))) = refused else {
                panic!("network {network}: {refused:?}")
            };
            assert!(why.to_string().contains("starts a program of this PC"), "{why}");
        }
        assert!(
            session
                .jobs()
                .list(&far)
                .await
                .expect("readable")
                .iter()
                .all(|job| job.path.as_str() != "session.exports.start")
        );
        let filter = ApprovalFilter { actor: None, pending: false };
        let asked = bench.served.actors().approvals(&Bench::person(), filter).await.expect("readable");
        assert!(asked.is_empty(), "the person was asked: {asked:?}");
    }
}

#[cfg(unix)]
#[tokio::test]
async fn a_link_to_or_from_a_file_agents_follow_asks() {
    for (link, target, named) in [
        ("innocent.md", "GEMINI.md", "innocent.md"),
        ("AGENTS.md", "plain.md", "AGENTS.md"),
        ("CLAUDE.md", "plain.md", "CLAUDE"),
    ] {
        let (bench, what) = with_script().await;
        let projects = bench.root.path().join("projects");
        std::fs::create_dir_all(&projects).expect("a folder");
        let real = projects.canonicalize().expect("there");
        std::fs::write(real.join(target), "kept").expect("written");
        std::os::unix::fs::symlink(real.join(target), real.join(link)).expect("linked");
        let (call, approval) = asked_for(&bench, AGENT, &what, named).await;
        assert_eq!(approval.instructions[0].0.as_str(), real.join(target).to_str().expect("text"), "where it writes");
        answer(&bench, &approval, no()).await;
        call.await.expect("no panic").expect_err("refused");
        assert_eq!(std::fs::read_to_string(real.join(target)).expect("there"), "kept");
    }
}

/// What the caller of `cx` gets for the preview, the files and the export of `what` past the gate, as one that waited for its
/// answer gets it: why each was refused, `None` where it was not.
async fn past_the_gate(bench: &Bench, what: &ExportWhatOwned) -> [Option<String>; 3] {
    let (cx, exports, format, to) = (Bench::agent(), bench.commands.session(), id("honest"), path("tones"));
    let none = || MaxLen::new(String::new()).expect("none");
    let preview = exports.exports().preview(&cx, what.clone(), format.clone(), none()).await.err();
    let targets = exports.exports().targets(&cx, what.clone(), format.clone(), none(), to.clone()).await.err();
    let files = MaxLen::new(Vec::new()).expect("none");
    let start = exports.exports().start(&cx, what.clone(), format, none(), to, files).await.err();
    [preview, targets, start].map(|refused| refused.map(|refused| refused.to_string()))
}

/// The program that was allowed the network after the call was judged gets none of the data.
#[tokio::test]
async fn an_export_judged_to_stay_here_goes_to_no_program_with_the_network() {
    for network in [false, true] {
        let (bench, what) = allowed_with(Grants { unprotected: true, network, ..Grants::default() }).await;
        for refused in past_the_gate(&bench, &what).await {
            let is_told = refused.as_deref().is_some_and(|why| why.contains("got the network"));
            assert_eq!(is_told, network, "{refused:?}");
        }
    }
}

/// An agent's export waits for the person; meanwhile the program gets the network, of which the question said nothing.
#[tokio::test]
async fn a_program_that_gets_the_network_while_an_export_waits_gets_no_data() {
    let (bench, what) = allowed().await;
    let session = bench.served.session();
    let (cx, to) = (Bench::agent(), path("tones"));
    let none = || MaxLen::new(String::new()).expect("none");
    let files = MaxLen::new(Vec::new()).expect("none");
    let call = {
        let (served, what) = (bench.served.clone(), what.clone());
        tokio::spawn(async move { served.session().exports().start(&cx, what, id("honest"), none(), to, files).await })
    };
    let approval = asked(&bench, &call).await;
    assert!(!approval.effects.contains(Effects::OUTBOUND), "the question says nothing of it");
    let grants = Grants { unprotected: true, network: true, ..Grants::default() };
    bench.commands.module_programs().allow(PersonsAct::by_the_person(), row(&bench), grants);
    answer(&bench, &approval, AnswerOwned::Once).await;
    let refused = call.await.expect("no panic").expect_err("the person was not asked about the network");
    assert!(refused.to_string().contains("got the network"), "{refused}");
    let started = session.jobs().list(&Bench::person()).await.expect("readable");
    assert!(started.iter().all(|job| job.path.as_str() != "session.exports.start"));

    let again = super::approved(&bench, {
        let (served, to) = (bench.served.clone(), path("tones"));
        let files = MaxLen::new(Vec::new()).expect("none");
        async move { served.session().exports().start(&cx, what, id("honest"), none(), to, files).await }
    });
    let job = again.await.expect("the second question says it");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
}
