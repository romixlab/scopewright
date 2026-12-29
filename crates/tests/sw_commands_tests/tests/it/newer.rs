//! A project saved by a newer build (PLAT-8): refused as such, and left as it is.

use crate::Bench;
use crate::project::at;
use crate::session::{cycle, refused};
use std::path::Path;
use sw_api::Scopewright as _;
use sw_capture::eventfull_store::{self, ProjectFile};
use sw_session_api::{NewerFormat, Project as _, Session as _, SessionError};
use ww_api::prelude::RefVec;
use ww_tape::{
    ChainOptions, ClockOrigin, ClockSpec, EventsDef, Items, Magnitude, PieceTapes, Segment, TrackKind, TrackRepeat, TrackSpec, TypeRef,
};
use ww_tape_mux::{MuxOptions, TapeMux};

/// Writes to the project at `path` what a build of wire `wire` writes when it opens one: its project track defined
/// again, the entry type on that wire.
fn written_on(path: &Path, wire: eventfull_core::WireVersion) {
    let id = ProjectFile::read_id(path).expect("a project");
    let tapes = ww_tape_fs::FilePieces::file(path);
    let options = ChainOptions { tapes: PieceTapes::One, ..ChainOptions::default() };
    let (mux, _) = TapeMux::resume(tapes, id.to_tape(), 0, options, MuxOptions::default()).expect("the writer resumes");
    let root = ww_tape::api_root_id("eventfull_store");
    let clock = eventfull_store::project::ENTRY_CLOCK;
    let clock = mux
        .define_clock(ClockSpec {
            key: ww_tape::clock_key(root, &[Segment::Name(clock)], 1),
            rate: Magnitude::pow10(9).into(),
            resolution: Magnitude::pow10(-9).into(),
            origin: ClockOrigin::UnixEpoch,
            label: clock,
            owner: [0; 32],
        })
        .expect("the entry clock");
    let entry = TypeRef {
        wire: Some(wire),
        ..eventfull_core::type_ref(eventfull_store::project::ENTRY_PATH)
    };
    let track = mux
        .define_track(TrackSpec {
            key: ww_tape::track_key(root, &[Segment::Name(eventfull_store::project::PROJECT_TRACK)]),
            clock,
            dimensions: RefVec::Slice { slice: &[] },
            items: Items::ShrinkWrap(entry),
            label: "project",
            repeat: TrackRepeat::Stream,
            kind: TrackKind::Events(EventsDef::INSTANTS),
            relations: RefVec::Slice { slice: &[] },
            owner: [0; 32],
            defined_twice: false,
        })
        .expect("the project track again");
    mux.put_definitions(&[track]).expect("its definition");
    mux.close().expect("closed");
}

#[tokio::test(start_paused = true)]
async fn a_project_of_a_newer_build_is_refused_as_one() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("newer.wwt");
    let bench = Bench::on_files();
    cycle(&bench).await;
    bench.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    drop(bench);

    let reads = eventfull_core::VERSION;
    let newer = reads.next_revision();
    written_on(&file, newer);
    let before = std::fs::read(&file).expect("the project file");

    let bench = Bench::on_files();
    let answer = bench.served.session().open(&Bench::person(), at(&file)).await;
    let format = NewerFormat::Wire {
        line: newer.line.0,
        revision: newer.revision.0,
        reads_line: reads.line.0,
        reads_revision: reads.revision.0,
    };
    let message = answer.as_ref().err().map(ToString::to_string).unwrap_or_default();
    assert_eq!(refused(answer), Some(SessionError::NewerProject { format }));
    assert!(message.contains("saved by a newer Scopewright"), "{message}");
    assert!(message.contains(&format!("wire {newer}")), "{message}");
    assert!(bench.commands.take_newer_refused(), "the window offers the newer release");
    assert_eq!(std::fs::read(&file).expect("the project file"), before, "a refused open writes nothing");
}
