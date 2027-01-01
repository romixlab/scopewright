//! A PC with one saved project, whose links run on the loopback, by a time the test moves.

use core::net::Ipv4Addr;
use core::time::Duration;
use eventfull_store::{ProjectFile, ProjectOptions};
use std::path::PathBuf;
use std::sync::Arc;
use sw_api_types::SessionId;
use sw_commands::{NewShare, Sharer as _};
use sw_paths::Folders;
use sw_settings::ShareSettings;
use sw_share::Shares;
use sw_share::testing::{Dialled, ManualTime};
use sw_share_api::{GuestPresence, GuestViewOwned, LinkLife, ShareId, ShareStateOwned, ShareViewOwned};
use sw_share_guest_api::{FilesNowOwned, KnockOwned, Seen};
use ww_si::{Millis, Secs};

/// The session of the shared project.
pub const SESSION: SessionId = SessionId(1);
/// How long a link of the tests lives unless they say otherwise.
pub const LIFE: Duration = Duration::from_secs(3_600);
/// The longest a test waits for the other end; no outcome rests on it.
const WAIT_MAX: Duration = Duration::from_secs(60);
/// How long a refusal is held back, so that its time tells nothing.
const REFUSAL_WAIT: Duration = Duration::from_millis(250);
/// Between two looks.
const LOOK_EVERY: Duration = Duration::from_millis(5);

/// A PC of the test.
pub struct Pc {
    pub shares: Arc<Shares>,
    pub time: ManualTime,
    pub root: Arc<tempfile::TempDir>,
    settings: ShareSettings,
}

impl Pc {
    pub fn new() -> Self {
        Self::within(ShareSettings::default())
    }

    /// A PC whose links are held within `settings`.
    pub fn within(settings: ShareSettings) -> Self {
        let root = Arc::new(tempfile::tempdir().expect("a scratch folder"));
        ProjectFile::create(&root.path().join("bench.wwt"), ProjectOptions::deterministic()).expect("a project");
        Self::on(root, ManualTime::default(), settings)
    }

    fn on(root: Arc<tempfile::TempDir>, time: ManualTime, settings: ShareSettings) -> Self {
        let folders = Folders::under(root.path().join("app"));
        let shares = Shares::on_loopback(Arc::new(time.clone()), folders, settings.clone(), || {});
        Self { shares: Arc::new(shares), time, root, settings }
    }

    /// The app of this PC once more, after its exit, which kept one link; it takes up what was kept.
    pub async fn again(self) -> Self {
        let Self { shares, time, root, settings } = self;
        drop(shares);
        // the process of a real app is gone by now, and its port with it
        let folder = Folders::under(root.path().join("app")).shares();
        let mut kept = std::fs::read_dir(folder).expect("the folder").map(|file| file.expect("an entry").path());
        let kept = kept.find(|file| file.extension().is_some_and(|kind| kind == "json")).expect("a kept link");
        let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(kept).expect("read")).expect("JSON");
        let port = kept["port"].as_u64().and_then(|port| u16::try_from(port).ok()).expect("a port");
        until("the port is free", || std::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, port)).is_ok()).await;
        let again = Self::on(root, time, settings);
        again.shares.resume().expect("resumed");
        again
    }

    pub fn project(&self) -> PathBuf {
        self.root.path().join("bench.wwt")
    }

    /// A link to the project.
    pub async fn link(&self) -> (ShareId, String) {
        self.link_of(LinkLife::For { time: Secs::new(u32::try_from(LIFE.as_secs()).expect("short")) }, false)
            .await
    }

    pub async fn link_of(&self, life: LinkLife, kept: bool) -> (ShareId, String) {
        let new = NewShare {
            file: self.project(),
            title: "bench".to_owned(),
            session: SESSION,
            life,
            kept,
        };
        let share = self.shares.start(new).await.expect("a link");
        (share, self.text(share))
    }

    pub fn text(&self, share: ShareId) -> String {
        self.shares.link(share).expect("it lives").0.to_string()
    }

    pub fn list(&self) -> ShareStateOwned {
        self.shares.list()
    }

    pub fn share(&self, id: ShareId) -> ShareViewOwned {
        self.list().shares.iter().find(|share| share.id == id).cloned().expect("it is listed")
    }

    /// Guest `name` once it asks.
    pub async fn asking(&self, share: ShareId, name: &str) -> GuestViewOwned {
        let find = || self.share(share).guests.iter().find(|guest| guest.name.as_str() == name).cloned();
        until("the guest asks", || find().is_some_and(|guest| guest.presence == GuestPresence::Asks)).await;
        find().expect("it asks")
    }

    /// A guest called `name`, let in through `link`.
    pub async fn guest(&self, (share, link): (ShareId, &str), name: &str) -> Dialled {
        let guest = Dialled::dial(link, None).await.expect("the secret is right");
        let (answer, ()) = tokio::join!(guest.knock(name), async {
            let asking = self.asking(share, name).await;
            self.shares.answer(share, asking.id, true).expect("let in");
        });
        assert!(matches!(answer, Ok(KnockOwned::Welcome { .. })), "{answer:?}");
        guest
    }
}

/// What `answer` comes to while the time of `pc` goes on: a refusal is held back for a moment of that time.
pub async fn as_time_passes<T>(pc: &Pc, answer: impl Future<Output = T>) -> T {
    let mut answer = core::pin::pin!(answer);
    loop {
        if let Ok(answer) = tokio::time::timeout(LOOK_EVERY, &mut answer).await {
            return answer;
        }
        pc.time.advance(REFUSAL_WAIT);
    }
}

/// Settings under which a connection has all the time a test takes to prove itself.
pub fn patient() -> ShareSettings {
    ShareSettings { proof_wait: ww_si::Secs::new(3_600), ..ShareSettings::default() }
}

/// Waits until `is` holds.
pub async fn until(what: &str, is: impl Fn() -> bool) {
    let look = async {
        while !is() {
            tokio::time::sleep(LOOK_EVERY).await;
        }
    };
    assert!(tokio::time::timeout(WAIT_MAX, look).await.is_ok(), "waited too long: {what}");
}

/// The whole list of files, as `guest` gets it.
pub async fn files(guest: &Dialled) -> FilesNowOwned {
    guest.files(Seen::default(), Millis::new(0)).await.expect("a list")
}
