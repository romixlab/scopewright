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

/// A follow of at most `limit` items on a clock that never reaches its deadline.
fn at_most(limit: usize) -> Until<'static> {
    Until {
        clock: &StillClock,
        deadline: SessionTime::new(Nanos::new(1)),
        room: Room {
            limit: NonZeroUsize::new(limit).expect("a limit above 0"),
            size_max: ReplySize::new(500),
            reply_max: ReplySize::new(1012),
        },
    }
}

/// The reply of `follow`, which has to answer without its deadline.
async fn at_once(follow: impl Future<Output = Result<Map<String, Value>, FaceError>>) -> Map<String, Value> {
    let reply = futures_lite::future::poll_once(follow).await;
    reply.expect("the follow answers with its limit reached").expect("a reply")
}

fn number(bytes: &[u8]) -> Result<Value, FaceError> {
    Ok(json!(bytes[0]))
}

#[tokio::test]
async fn a_plain_stream_answers_as_soon_as_its_limit_came() {
    let open = |items: Vec<u8>| item_stream(stream::iter(items).map(|n| Ok(vec![n])).chain(stream::pending()));
    let reply = at_once(plain(open(vec![1, 2]), &at_most(2), number)).await;
    assert_eq!(reply["items"], json!([1, 2]));
    assert_eq!((&reply["more"], &reply["ended"]), (&json!(false), &json!(false)), "nothing is left, and it goes on");

    let reply = at_once(plain(open(vec![1, 2, 3]), &at_most(2), number)).await;
    assert_eq!(reply["items"], json!([1, 2]));
    assert_eq!(reply["more"], true, "the third is left");
}

#[tokio::test]
async fn a_counted_stream_answers_as_soon_as_its_limit_came() {
    let open = |session: Session| {
        let first = [Positioned::Session(session), Positioned::item(0, vec![1])];
        item_stream(stream::iter(first).map(Ok).chain(stream::pending()))
    };
    let reply = at_once(positioned(open(Session::new(7, 0)), &at_most(1), number)).await;
    assert_eq!(reply["next"], json!({ "session": 7, "pos": 1 }));
    assert_eq!((&reply["more"], &reply["ended"]), (&json!(false), &json!(false)), "nothing is left, and it goes on");

    let backlog = Session { oldest: 0, resume_from: Some(0), ..Session::new(7, 3) };
    let reply = at_once(positioned(open(backlog), &at_most(1), number)).await;
    assert_eq!(reply["more"], true, "the backlog up to 3 is left, though its next item is still on its way");
}
