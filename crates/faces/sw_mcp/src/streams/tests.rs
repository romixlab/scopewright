//! How a `follow` reads a stream, without a session.

use super::*;
use futures_lite::stream;
use sw_api_types::SessionTime;
use sw_commands::Tick;
use wire_weaver::call::{BoxFuture, item_stream};

/// A clock on which no time passes: the stream's own end stops the follow.
struct StillClock;

impl Clock for StillClock {
    fn now(&self) -> SessionTime {
        SessionTime::new(Nanos::new(0))
    }

    fn wall_zero(&self) -> Tick {
        Tick(0)
    }

    fn sleep_until(&self, _at: SessionTime) -> BoxFuture<'static, ()> {
        Box::pin(std::future::pending())
    }
}

#[tokio::test]
async fn a_counted_item_no_reply_has_room_for_is_told_and_passed() {
    let texts = ["small".to_owned(), "x".repeat(600), "after".to_owned()];
    let items = (0..).zip(texts).map(|(pos, text)| Positioned::item(pos, text.into_bytes()));
    let all: Vec<_> = [Positioned::Session(Session::new(7, 0))].into_iter().chain(items).map(Ok).collect();
    let room = Room {
        limit: FOLLOW_ITEMS_MAX,
        size_max: ReplySize::new(500),
        reply_max: ReplySize::new(1012),
    };
    let read = |bytes: &[u8]| Ok(json!(String::from_utf8_lossy(bytes)));
    let until = Until {
        clock: &StillClock,
        deadline: SessionTime::new(Nanos::new(1)),
        room,
    };
    let reply = positioned(item_stream(stream::iter(all)), &until, read).await.expect("a reply");
    let items = reply["items"].as_array().expect("the items");
    assert_eq!((&items[0]["value"], &items[2]["value"]), (&json!("small"), &json!("after")));
    let why = items[1]["value"]["unreadable"].as_str().expect("why it is not here");
    assert!(why.contains("1012"), "the limit is named: {why}");
    assert_eq!(reply["next"], json!({ "session": 7, "pos": 3 }), "the next follow goes on after all three");
    assert_eq!(reply["ended"], true);
}
