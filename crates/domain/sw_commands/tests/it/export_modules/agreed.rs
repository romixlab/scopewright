//! What the person agreed to holds as they saw it: the files of an export.

use super::{allowed, ended, files, id, sorted, start, targets};
use crate::Bench;
use crate::sound::path;
use sw_api::Scopewright as _;
use sw_session_api::{ExportTargetOwned, Exports as _, JobStateOwned, Session as _, SessionError};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

#[tokio::test]
async fn a_file_nobody_was_told_of_is_not_written() {
    let (bench, what) = allowed().await;
    let folder = bench.root.path().join("out");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    assert_eq!(targets(&bench, &what, "grows", &folder).await.expect("told"), ["tones.txt"]);
    let job = start(&bench, &what, "grows", &folder).await.expect("begun");
    let JobStateOwned::Failed { error } = ended(&bench, job).await else {
        panic!("it wrote a file nobody was told of")
    };
    assert!(error.contains("tones_2.txt"), "{}", error.as_str());
    assert_eq!(files(&folder), Vec::<String>::new());
}

#[tokio::test]
async fn a_file_agreed_to_as_a_new_one_is_not_written_over() {
    let (bench, what) = allowed().await;
    let folder = bench.root.path().join("out");
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let file = |name: &str| path(folder.join(name).to_str().expect("text"));
    let begin = async || {
        let new = |name| ExportTargetOwned { path: file(name), exists: false };
        let files = MaxLen::new(vec![new("tones.txt"), new("tones_2.txt")]).expect("few files");
        let none = MaxLen::new(String::new()).expect("none");
        let session = bench.served.session();
        session
            .exports()
            .start(&Bench::person(), what.clone(), id("pair"), none, file("tones.txt"), files)
            .await
    };
    let job = begin().await.expect("begun");
    assert_eq!(ended(&bench, job).await, JobStateOwned::Done);
    assert_eq!(sorted(files(&folder)), ["tones.txt", "tones_2.txt"]);
    let again = begin().await;
    assert!(matches!(again, Err(CallError::Api(SessionError::Exists))), "{again:?}");
}
