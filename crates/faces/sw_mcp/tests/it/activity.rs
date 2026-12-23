//! What an agent's calls show of it to the people in its project (AI-25).

use crate::{Bench, cycle, params};
use futures_lite::StreamExt as _;
use sw_api::Scopewright as _;
use sw_api::sw_view_api::{ActivityOwned, View as _};
use sw_api_types::ActorId;
use wire_weaver::CallContext;

impl Bench {
    /// The agent connected.
    fn agent(&self) -> ActorId {
        let all = self.commands.actors().list();
        all.iter().find(|actor| actor.name.as_str() == "claude-code#1").expect("it joined").id
    }

    /// What `actor` does, as the session tells its people; `None` when it is not in the view.
    async fn activity(&self, actor: ActorId) -> Option<ActivityOwned> {
        let opened = self.served.view().presence(&CallContext::local()).await.expect("the stream opens");
        let Ok(((), mut presence)) = opened else {
            panic!("the presence stream opens")
        };
        let now = presence.next().await.expect("the presence now").expect("an item");
        now.actors.iter().find(|entry| entry.actor == actor).map(|entry| entry.activity.clone())
    }
}

#[tokio::test(start_paused = true)]
async fn a_call_shows_what_the_agent_does_until_it_ends() {
    let mut bench = Bench::new().await;
    let agent = bench.agent();
    assert_eq!(bench.activity(agent).await, None, "it did nothing yet");
    let peer = bench.client.peer().clone();
    let call = tokio::spawn(async move { peer.call_tool(params("execute", cycle())).await });
    bench.notes.recv().await.expect("a progress notification");
    let Some(ActivityOwned::Running(path)) = bench.activity(agent).await else {
        panic!("the call shows")
    };
    assert_eq!(path.as_str(), "devices.pw0.plug.vbus_cycle");

    // a read beside it ends first
    bench.ok("list", serde_json::json!({})).await;
    assert_eq!(bench.activity(agent).await, Some(ActivityOwned::Running(path)), "the held call goes on");

    call.abort();
    bench.client.cancel().await.expect("the client closes");
    bench.face.await.expect("the face's task").expect("the session ends cleanly");
    let opened = bench.served.view().presence(&CallContext::local()).await.expect("the stream opens");
    let Ok(((), mut presence)) = opened else {
        panic!("the presence stream opens")
    };
    let now = presence.next().await.expect("the presence now").expect("an item");
    assert!(now.actors.iter().all(|entry| entry.actor != agent), "one that left is in the view no more");
}

#[tokio::test(start_paused = true)]
async fn an_agent_whose_call_ended_is_idle() {
    let bench = Bench::new().await;
    bench.ok("list", serde_json::json!({})).await;
    assert_eq!(bench.activity(bench.agent()).await, Some(ActivityOwned::Idle));
}
