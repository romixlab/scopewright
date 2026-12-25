//! What an agent or a script names the file of an export program: a file of its format
//! (AI-9).

use super::{SCRIPT, allowed, ended, files, id};
use crate::sound::path;
use crate::{AGENT, Bench};
use sw_actors::{Connection, Trust};
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{DeviceMatchOwned, Effects, GrantEnd, GrantSpecOwned};
use sw_session_api::{ExportWhatOwned, Exports as _, JobId, JobStateOwned, Session as _, SessionError};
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
