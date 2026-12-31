//! Pose sets as they lie in a project.
#![expect(clippy::indexing_slicing, reason = "tests index what they built; a wrong index is a failed test")]

use std::path::Path;
use std::sync::Arc;
use sw_api_types::DataPathOwned;
use sw_capture::eventfull_store::{Store, StoreOptions};
use sw_capture::{Actor, ActorId};
use sw_data::files::FileWriter;
use sw_poses::fixtures::{ARM, ARM_FILE, chain};
use sw_poses::{kept, robot, text};
use sw_poses_api::{JointBindingOwned, JointKind, PoseErrorOwned, PoseSetOwned};
use ww_api::prelude::MaxLen;
use ww_si::IndexFrom1;

const BY: Actor = Actor { id: ActorId(1), session: 0 };

fn path(path: &str) -> DataPathOwned {
    DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path"))
}

fn put(store: &Arc<Store>, path: &str, bytes: &str) {
    let mut file = FileWriter::begin(store, path, false).expect("a free path");
    file.write(bytes.as_bytes()).expect("written");
    file.finish(BY, None).expect("listed");
}

/// A project with the made-up arm in it.
fn with_arm(root: &Path) -> Arc<Store> {
    let store = Arc::new(Store::open(&root.join("p.wwt"), StoreOptions::deterministic()).expect("a project"));
    put(&store, ARM, ARM_FILE);
    store
}

/// The binding a joint line of a text makes.
fn binding(line: &str) -> JointBindingOwned {
    let set = text::read(&format!("pose-set model=\"{ARM}\" {{ {line} }}")).expect("a pose set");
    set.joints[0].clone()
}

fn joints(store: &Store) -> Vec<String> {
    let PoseSetOwned { joints, .. } = kept::load(store, "crane").expect("a pose set").set;
    joints
        .iter()
        .map(|bound| format!("{} {}", bound.joint.as_str(), bound.source.path.as_str()))
        .collect()
}

#[test]
fn each_change_is_one_step_that_an_undo_takes_back() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let store = with_arm(root.path());
    kept::make(&store, BY, ("crane", path(ARM))).expect("made");
    assert_eq!(kept::list(&store).sets[0].name.as_str(), "crane");
    kept::bind(&store, BY, ("crane", binding("joint shoulder track=\"crane/m1\" unit=deg"))).expect("bound");
    kept::bind(&store, BY, ("crane", binding("joint shoulder track=\"crane/m2\" unit=deg"))).expect("bound anew");
    kept::bind(&store, BY, ("crane", binding("joint lift track=\"crane/m3\" unit=mm"))).expect("bound");
    assert_eq!(joints(&store), ["shoulder m2", "lift m3"]);
    kept::unbind(&store, BY, ("crane", "shoulder")).expect("taken away");
    assert_eq!(joints(&store), ["lift m3"]);

    store.undo_as(BY).expect("the binding is back");
    assert_eq!(joints(&store), ["shoulder m2", "lift m3"]);
    kept::remove(&store, BY, "crane").expect("removed");
    assert_eq!(kept::load(&store, "crane"), Err(PoseErrorOwned::NoSet));
    assert!(kept::list(&store).sets.is_empty());
    store.undo_as(BY).expect("the pose set is back");
    assert_eq!(joints(&store), ["shoulder m2", "lift m3"]);
}

#[test]
fn what_does_not_fit_changes_nothing() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let store = with_arm(root.path());
    put(&store, "files/notes.md", "no robot");
    let make = |name: &str, robot: &str| kept::make(&store, BY, (name, path(robot)));
    for robot in ["files/notes.md", "files/models/none.urdf"] {
        assert!(matches!(make("crane", robot), Err(PoseErrorOwned::NoRobot { .. })), "{robot}");
    }
    for name in ["", "a/b", "..", &"a".repeat(65)] {
        assert!(matches!(make(name, ARM), Err(PoseErrorOwned::BadName { .. })), "{name}");
    }
    assert!(kept::list(&store).sets.is_empty());

    make("crane", ARM).expect("made");
    assert_eq!(make("crane", ARM), Err(PoseErrorOwned::Taken));
    let bind = |line: &str| kept::bind(&store, BY, ("crane", binding(line)));
    assert_eq!(bind("joint tail track=\"crane/m1\""), Err(PoseErrorOwned::NotInRobot));
    for line in [
        "joint wrist track=\"crane/m1\"",
        "joint lift track=\"crane/m1\" unit=deg",
        "joint shoulder track=\"crane/m1\" zero=(mm)3",
    ] {
        assert!(matches!(bind(line), Err(PoseErrorOwned::BadBinding { .. })), "{line}");
    }
    assert_eq!(kept::unbind(&store, BY, ("crane", "lift")), Err(PoseErrorOwned::NotBound));
    assert!(matches!(kept::write(&store, BY, ("crane", "pose-set {")), Err(PoseErrorOwned::BadText { .. })));
    assert!(joints(&store).is_empty());
}

#[test]
fn a_text_put_in_is_kept_as_it_is() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let store = with_arm(root.path());
    let text = format!("// the big one\npose-set model=\"{ARM}\" {{\n  joint elbow track=\"crane/m2\"\n}}\n");
    kept::write(&store, BY, ("crane", &text)).expect("made from the text");
    assert_eq!(kept::text_of(&store, "crane").as_ref(), Ok(&text));
    kept::write(&store, BY, ("crane", &text.replace("m2", "m5"))).expect("in its place");
    assert_eq!(joints(&store), ["elbow m5"]);
    store.undo_as(BY).expect("the first is back");
    assert_eq!(kept::text_of(&store, "crane"), Ok(text));
}

#[test]
fn the_joints_of_a_robot_are_numbered_from_1_and_come_by_pages() {
    let root = tempfile::tempdir().expect("a scratch folder");
    let store = with_arm(root.path());
    kept::make(&store, BY, ("crane", path(ARM))).expect("made");
    kept::bind(&store, BY, ("crane", binding("joint lift track=\"crane/m3\""))).expect("bound");
    let set = kept::load(&store, "crane").expect("a pose set").set;
    let page = robot::page(&robot::read(&store, ARM).expect("a robot"), &set, IndexFrom1::try_new(1).expect("from 1"));
    let told: Vec<_> = page
        .joints
        .iter()
        .map(|joint| (joint.number.get(), joint.name.as_str(), joint.kind, joint.is_bound))
        .collect();
    assert_eq!(
        told,
        [
            (1, "shoulder", JointKind::Turning, false),
            (2, "lift", JointKind::Sliding, true),
            (3, "elbow", JointKind::Turning, false),
            (4, "wrist", JointKind::Fixed, false),
            (5, "grip", JointKind::Turning, false),
        ]
    );
    assert!(page.joints[4].follows);
    assert_eq!((page.parts.get(), page.next), (6, None));

    put(&store, "files/chain.urdf", &chain(100));
    let long = robot::read(&store, "files/chain.urdf").expect("a robot");
    let first = robot::page(&long, &set, IndexFrom1::try_new(1).expect("from 1"));
    assert_eq!((first.joints.len(), first.next), (64, Some(IndexFrom1::try_new(65).expect("from 1"))));
    let rest = robot::page(&long, &set, IndexFrom1::try_new(65).expect("from 1"));
    assert_eq!((rest.joints.len(), rest.joints[0].name.as_str(), rest.next), (36, "j65", None));
}
