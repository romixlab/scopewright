//! A session for imports: a project in a scratch folder, and work that runs when the test says.

use eventfull_core::{Actor, ActorId as StoreActor, ProducerOwned, RunRecordOwned};
use eventfull_store::{Store, StoreOptions};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use sw_api_types::ActorId;
use sw_data::disk::Weighs;
use sw_data::tables::Maker;
use sw_imports::{FoundFile, ImportHost};
use sw_jobs::Work;
use sw_session_api::{ChangeKind, OpenedFile};
use sw_session_host::Tasks;
use wire_weaver::call::BoxFuture;
use ww_si::Bytes;
use ww_version::{FullVersionOwned, VersionOwned};

/// What stays free on the drive without a yes of the person.
pub(crate) const KEPT_FREE: Bytes<u64> = Bytes::new(1_000_000);

/// The person.
pub(crate) const ANNE: ActorId = ActorId(1);

type Job = Box<dyn FnOnce() + Send>;

pub(crate) struct Session {
    root: tempfile::TempDir,
    store: Mutex<Arc<Store>>,
    work: Work,
    tasks: Arc<dyn Tasks>,
    threads: Arc<Threads>,
    listed: Mutex<Vec<String>>,
    is_stopped: AtomicBool,
    maker_panics: AtomicBool,
    room: Mutex<Option<Bytes<u64>>>,
    may_fill: AtomicBool,
}

/// Runs work at once, holds it, or has no thread for it.
#[derive(Default)]
struct Threads {
    holds: AtomicBool,
    refuses: AtomicBool,
    held: Mutex<Vec<Job>>,
}

impl Tasks for Threads {
    fn spawn(&self, name: &str, _work: BoxFuture<'static, ()>) -> io::Result<()> {
        panic!("an import waits for the disk, so {name} is blocking work")
    }

    fn blocking(&self, _name: &str, work: Job) -> io::Result<()> {
        if self.refuses.load(Ordering::Relaxed) {
            return Err(io::Error::other("no thread is left"));
        }
        if self.holds.load(Ordering::Relaxed) {
            locked(&self.held).push(work);
        } else {
            work();
        }
        Ok(())
    }
}

fn locked<T>(of: &Mutex<T>) -> MutexGuard<'_, T> {
    of.lock().expect("no test panics with it")
}

fn project(at: &Path) -> Arc<Store> {
    Arc::new(Store::open(at, StoreOptions::deterministic()).expect("a project"))
}

impl Session {
    pub(crate) fn new() -> Arc<Self> {
        let root = tempfile::tempdir().expect("a scratch folder");
        let threads = Arc::<Threads>::default();
        Arc::new(Self {
            store: Mutex::new(project(&root.path().join("p.wwt"))),
            root,
            work: Work::default(),
            tasks: threads.clone(),
            threads,
            listed: Mutex::default(),
            is_stopped: AtomicBool::new(false),
            maker_panics: AtomicBool::new(false),
            room: Mutex::default(),
            may_fill: AtomicBool::default(),
        })
    }

    pub(crate) fn root(&self) -> &Path {
        self.root.path()
    }

    /// The paths that were listed, in order.
    pub(crate) fn listed(&self) -> Vec<String> {
        locked(&self.listed).clone()
    }

    pub(crate) fn open_another(&self) {
        *locked(&self.store) = project(&self.root().join("q.wwt"));
    }

    pub(crate) fn stop_actors(&self) {
        self.is_stopped.store(true, Ordering::Relaxed);
    }

    pub(crate) fn hold_work(&self) {
        self.threads.holds.store(true, Ordering::Relaxed);
    }

    pub(crate) fn refuse_work(&self) {
        self.threads.refuses.store(true, Ordering::Relaxed);
    }

    pub(crate) fn run_held(&self) {
        let held = core::mem::take(&mut *locked(&self.threads.held));
        for work in held {
            work();
        }
    }

    pub(crate) fn leave_room(&self, room: Option<Bytes<u64>>) {
        *locked(&self.room) = room;
    }

    pub(crate) fn panic_for_its_maker(&self) {
        self.maker_panics.store(true, Ordering::Relaxed);
    }
}

impl ImportHost for Session {
    fn work(&self) -> &Work {
        &self.work
    }

    fn tasks(&self) -> &Arc<dyn Tasks> {
        &self.tasks
    }

    fn store(&self) -> Arc<Store> {
        locked(&self.store).clone()
    }

    fn maker(&self, _actor: ActorId) -> Maker {
        assert!(!self.maker_panics.load(Ordering::Relaxed), "as the test asked");
        Maker {
            by: Actor { id: StoreActor(0), session: 0 },
            record: RunRecordOwned {
                producer: ProducerOwned {
                    id: "test".into(),
                    version: FullVersionOwned::new("sw_imports".into(), VersionOwned::new(0, 1, 0)),
                    git_sha: String::new(),
                },
                settings: None,
                inputs: Vec::new(),
                covers: None,
                covers_parts: Vec::new(),
                application: None,
                aliases: Vec::new(),
            },
        }
    }

    fn goes_on(&self, _actor: ActorId) -> bool {
        !self.is_stopped.load(Ordering::Relaxed)
    }

    fn weighs(&self, size: Bytes<u64>) -> Weighs {
        Weighs {
            size,
            free: locked(&self.room).map(|room| room.saturating_add(KEPT_FREE)),
            ask_above: Bytes::new(1 << 20),
            keep_free: KEPT_FREE,
        }
    }

    fn let_fill(&self) {
        self.may_fill.store(true, Ordering::Relaxed);
    }

    fn room(&self) -> Option<Bytes<u64>> {
        let free = (*locked(&self.room))?.saturating_add(KEPT_FREE);
        let keep = if self.may_fill.load(Ordering::Relaxed) {
            Bytes::new(0)
        } else {
            KEPT_FREE
        };
        Some(free.saturating_sub(keep))
    }

    fn listed(&self, path: &str) {
        locked(&self.listed).push(path.to_owned());
    }

    fn take_sound(&self, _actor: ActorId, _sound: FoundFile) -> Result<OpenedFile, String> {
        Err("this session has no timeline".to_owned())
    }

    fn note(&self, _what: ChangeKind) {}
}
