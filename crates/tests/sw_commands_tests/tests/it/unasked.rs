//! What an agent does unasked although it keeps something on this PC (AI-3): it only adds a file of the app.

use crate::Bench;
use crate::project::path;
use crate::session::name;
use sw_actors_api::Actors as _;
use sw_api::Scopewright as _;
use sw_api_types::{ActorKind, ActorMatch, AnswerOwned, Decision, DeviceMatchOwned, Effects, PolicyOwned, RuleOwned};
use sw_layouts_api::Layouts as _;
use sw_session_api::{Project as _, Session as _};
use ww_api::prelude::MaxLen;

/// The agent makes a project and works on it.
async fn own_project(bench: &Bench) {
    let (session, agent) = (bench.served.session(), Bench::agent());
    let own = session.new(&agent, name("scratch")).await.expect("room for one more");
    session.attach(&agent, own).await.expect("open");
}

/// The agent's save of the project it is on as `to`, once the person answers the question it puts.
async fn saves_asked(bench: &Bench, to: &'static str) {
    let served = bench.served.clone();
    let call = tokio::spawn(async move { served.session().project().save_as(&Bench::agent(), path(to)).await });
    let asked = bench.pending().await.remove(0);
    assert_eq!(asked.path.as_str(), "session.project.save_as");
    let answered = bench.served.actors().answer(&Bench::person(), asked.id, AnswerOwned::Once).await;
    answered.expect("the person answers");
    call.await.expect("it ends").expect("saved");
}

#[tokio::test(start_paused = true)]
async fn an_agent_saves_its_own_project_unasked() {
    let bench = Bench::on_files();
    own_project(&bench).await;
    let project = bench.served.session();
    let project = project.project();
    project.save_as(&Bench::agent(), path("run-1")).await.expect("not asked");
    project.save(&Bench::agent()).await.expect("not asked");
    assert!(bench.root.path().join("projects/run-1.wwt").is_file());
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_before_it_saves_a_project_of_the_person() {
    let bench = Bench::on_files();
    saves_asked(&bench, "run-1").await;
}

#[tokio::test(start_paused = true)]
async fn an_agent_asks_again_once_the_person_worked_in_its_project() {
    let bench = Bench::on_files();
    own_project(&bench).await;
    let (session, person) = (bench.served.session(), Bench::person());
    let own = session.current(&Bench::agent()).await.expect("readable").id;
    session.attach(&person, own).await.expect("open");
    session.set_colour(&person, own, ww_si::Index::new(1)).await.expect("in the palette");
    saves_asked(&bench, "run-1").await;
}

#[tokio::test(start_paused = true)]
async fn a_new_layout_and_a_spill_are_not_asked_about_but_a_replaced_layout_is() {
    let bench = Bench::on_files();
    let agent = Bench::agent();
    bench.served.session().project().spill(&agent).await.expect("not asked");
    bench.served.layouts().save(&agent, name("bench")).await.expect("not asked");
    let served = bench.served.clone();
    let call = tokio::spawn(async move { served.layouts().replace(&Bench::agent(), name("bench")).await });
    assert_eq!(bench.pending().await.remove(0).path.as_str(), "layouts.replace");
    call.abort();
}

#[tokio::test(start_paused = true)]
async fn a_rule_the_person_wrote_still_asks() {
    let bench = Bench::on_files();
    let actors = bench.served.actors();
    let mut rules = actors.policy(&Bench::person()).await.expect("readable").rules.into_inner();
    let own = RuleOwned {
        actor: ActorMatch::Kind(ActorKind::Agent),
        device: DeviceMatchOwned::App,
        effects: Effects::PERSIST,
        decision: Decision::Ask,
    };
    rules.insert(0, own);
    let policy = PolicyOwned { rules: MaxLen::new(rules).expect("few") };
    actors.set_policy(&Bench::person(), policy).await.expect("the person sets it");
    let served = bench.served.clone();
    let call = tokio::spawn(async move { served.layouts().save(&Bench::agent(), name("bench")).await });
    assert_eq!(bench.pending().await.remove(0).path.as_str(), "layouts.save");
    call.abort();
}
