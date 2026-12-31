//! A card that refuses the settings written to it, with the error its methods have: the panel tells it, and never
//! takes the setting for set.

use crate::{AT_96K, Bench, ROLE};
use eventfull_audio_in::{FakeEndpoint, RefusalOwned};
use futures_lite::future::block_on;
use futures_lite::stream;
use std::sync::Arc;
use sw_audio_in::{Act, Acted};
use sw_tree::device::{self, Reached};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, encode};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use ww_api::mount::MountPresenceOwned;
use ww_api::ww_version::{ApiHashOwned, ApiHashPairOwned, FullVersionOwned, VersionOwned};
use ww_self::ApiBundleOwned;

/// The role the refusing card is mounted under.
const REFUSING: &str = "audio1";

/// A card of `api` that refuses each write as in use, when it `refuses`.
struct Card {
    api: Arc<ApiBundleOwned>,
    refuses: bool,
}

impl Card {
    fn in_use() -> RefusalOwned {
        RefusalOwned::WrongState { what: "the card records".to_owned() }
    }
}

impl ByPath for Card {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        Some(Arc::clone(&self.api))
    }

    fn request<'a>(&'a self, _cx: &'a CallContext, _path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        assert!(matches!(op, PathOp::Write(_)), "the test only writes: {op:?}");
        let answer = if self.refuses { Err(Self::in_use()) } else { Ok(()) };
        Box::pin(async move { encode::<Result<(), RefusalOwned>>(&answer).map(PathAnswer::Bytes) })
    }
}

impl MountBackend for Card {
    fn presence(&self) -> MountPresenceOwned {
        let empty = || ApiHashOwned { hash: Vec::new() };
        MountPresenceOwned::Up {
            api: FullVersionOwned::new("refusing_card".to_owned(), VersionOwned::new(0, 0, 0)),
            hash: ApiHashPairOwned { with_docs: empty(), no_docs: empty() },
            wire: None,
            load: None,
        }
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        Box::pin(stream::pending())
    }
}

/// What setting the format of a card that `refuses` gives.
fn set_format(refuses: bool) -> Result<Acted, String> {
    let bench = Bench::new(FakeEndpoint::umc202hd(), true);
    let reached = block_on(device::reach(bench.api.clone(), ROLE.to_owned()));
    let Ok(Reached::Up { model: Some(tagged), .. }) = reached else {
        panic!("the card tells its API")
    };
    bench.commands.mount(REFUSING, Arc::new(Card { api: tagged.model, refuses })).expect("a role");
    block_on(sw_audio_in::act::act(bench.api.clone(), REFUSING.to_owned(), Act::Format(Some(AT_96K))))
}

#[test]
fn a_refused_setting_tells_why() {
    assert_eq!(set_format(true), Err(Card::in_use().to_string()));
    assert_eq!(set_format(false), Ok(Acted::Set));
}
