//! The socket: who gets in, as whom, and what is left when it closes.

use crate::{Bench, WAIT_MAX, call, connect, me, until, window};
use serde_json::json;
use sw_serve::{SESSIONS_MAX, running};
use tokio::io::AsyncReadExt as _;

#[tokio::test]
async fn each_connection_is_an_agent_of_its_own() {
    let bench = Bench::new();
    let host = bench.host();
    let (one, two) = (connect(&host).await, connect(&host).await);
    let (first, second) = (me(&one).await, me(&two).await);
    assert_ne!(first, second, "two actors");
    assert!(first.to_string().contains("claude-code"), "named after the client: {first}");
    assert_eq!(bench.actors(), 3, "the person and two agents");
    drop(one);
    until("the first agent leaves", || bench.actors() == 2).await;
    assert_eq!(me(&two).await, second, "the other stays");
}

#[tokio::test]
async fn a_call_over_the_socket_waits_for_the_person() {
    let bench = Bench::new();
    let host = bench.host();
    let client = connect(&host).await;
    let peer = client.peer().clone();
    let cycle = json!({ "path": "devices.pw0.plug.vbus_cycle", "args": { "off": "500 ms" } });
    let held = tokio::spawn(async move { peer.call_tool(call("execute", cycle)).await });
    until("the call waits", || bench.waiting() == 1).await;
    assert!(bench.device.cycles().is_empty(), "nothing runs before the answer");
    drop(host);
    until("the closed host withdraws it", || bench.waiting() == 0).await;
    until("the agent leaves", || bench.actors() == 1).await;
    held.abort();
    assert!(bench.device.cycles().is_empty(), "and nothing ran");
}

#[cfg(unix)]
#[tokio::test]
async fn only_this_user_can_open_the_socket() {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = |path: &std::path::Path| std::fs::metadata(path).expect("it is there").permissions().mode() & 0o777;
    let bench = Bench::new();
    std::fs::create_dir(bench.dir()).expect("a folder");
    std::fs::set_permissions(bench.dir(), std::fs::Permissions::from_mode(0o755)).expect("open to all");
    let host = bench.host();
    assert_eq!(mode(&bench.dir()), 0o700, "a folder open to others is closed to them");
    assert_eq!(mode(host.socket()), 0o600);
}

#[tokio::test]
async fn each_window_has_a_socket_of_its_own() {
    let bench = Bench::new();
    let (one, two) = (bench.host(), bench.host());
    assert_eq!((one.window(), two.window()), (window(1), window(2)));
    assert_eq!(running(&bench.dir()), [window(1), window(2)]);
    me(&connect(&two).await).await;
    drop(one);
    until("the first closes its socket", || running(&bench.dir()) == [window(2)]).await;
}

#[cfg(unix)]
#[tokio::test]
async fn the_socket_file_of_a_crashed_window_is_replaced() {
    let bench = Bench::new();
    std::fs::create_dir(bench.dir()).expect("a folder");
    let left = std::os::unix::net::UnixListener::bind(window(1).socket(&bench.dir())).expect("a socket");
    drop(left);
    assert_eq!(running(&bench.dir()), [window(1)], "the file is still there");
    let host = bench.host();
    assert_eq!(host.window(), window(1));
    me(&connect(&host).await).await;
}

#[test]
fn closing_a_host_makes_running_forget_it_at_once() {
    let bench = Bench::new();
    let host = bench.host();
    assert_eq!(running(&bench.dir()), [window(1)], "the window listens");
    host.close();
    assert!(running(&bench.dir()).is_empty(), "closed, not merely dropped and left to its own time");
}

#[tokio::test]
async fn a_connection_over_the_limit_is_closed() {
    let bench = Bench::new();
    let host = bench.host();
    let mut open = Vec::new();
    for _ in 0..SESSIONS_MAX {
        open.push(ww_local_socket::connect(host.socket()).await.expect("it opens").0);
    }
    let (over, _) = ww_local_socket::connect(host.socket()).await.expect("the system takes it");
    let read = tokio::time::timeout(WAIT_MAX, over.into_inner().read(&mut [0; 1])).await;
    assert_eq!(read.expect("the host closes it").unwrap_or(0), 0, "closed unanswered");
    drop(open);
}
