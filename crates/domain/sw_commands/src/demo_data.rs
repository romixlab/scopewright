//! The example data of the Data page (DATA-1): a script that comes with the app and makes two small tables.
//!
//! The script is put into the project and run as any other of the person, whose click starts it. It has its own seed and
//! computes with basic arithmetic alone, so its tables are the same on every PC.

use futures_lite::StreamExt as _;
use sw_api::Caller;
use sw_api_types::DataPathOwned;
use sw_script_api::{
    CheckReportOwned, NewScriptOwned, ScriptId, ScriptRunId, ScriptRunOn, ScriptRunSpec, ScriptRunStateOwned, ScriptUse, Scripts as _,
    ScriptsError,
};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The name the script has in the project.
const NAME: &str = "example-data";
/// What it does; its two tables lie in `data/example`.
const TEXT: &str = include_str!("demo_data.rhai");
/// The table to show first.
const FIRST: &str = "data/example/converter";
/// All it may call: the click stands for this list and no longer one.
const CALLS: [&str; 3] = ["data.create", "data.append", "data.finish"];

/// The example data: the run that made it, and the table to show first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExampleData {
    /// The run of the script.
    pub run: ScriptRunId,
    /// Where the first table lies.
    pub first: DataPathOwned,
}

/// Puts the script of the example data into the project of `caller` and runs it to its end.
///
/// # Errors
///
/// As `scripts.create` and `scripts.run`: a script of its name is there already, or the app runs none. Unavailable with the
/// script's own words when it ended early. The script is then gone, so the next try starts anew.
pub async fn put_example_data(caller: &Caller) -> Result<ExampleData, CallError<ScriptsError>> {
    let new = NewScriptOwned {
        name: MaxLen::new(NAME.to_owned()).expect("the name is short"),
        used_as: ScriptUse::Program,
        text: MaxLen::new(TEXT.to_owned()).expect("the text fits a script"),
    };
    let script = caller.scripts().create(&caller.cx(), new).await?;
    match run(caller, script).await {
        Ok(run) => {
            let first = DataPathOwned(MaxLen::new(FIRST.to_owned()).expect("the path is short"));
            Ok(ExampleData { run, first })
        }
        Err(error) => {
            // why it did not run to its end matters more than a script left behind
            drop(caller.scripts().remove(&caller.cx(), script).await);
            Err(error)
        }
    }
}

/// Runs `script` to its end where it does what its text here does.
async fn run(caller: &Caller, script: ScriptId) -> Result<ScriptRunId, CallError<ScriptsError>> {
    let report = caller.scripts().check(&caller.cx(), script).await?;
    if !is_as_shipped(&report) {
        return Err(Error::denied("the script of the example data was changed before it ran").into());
    }
    let spec = ScriptRunSpec {
        script,
        revision: report.revision,
        on: ScriptRunOn::Session,
        seen: Some(report.list),
    };
    let run = caller.scripts().run(&caller.cx(), spec).await?;
    let ((), mut events) = caller.scripts().follow(&caller.cx(), run).await?.map_err(CallError::Api)?;
    // it ends with the run
    while events.next().await.is_some() {}
    let ended = caller.scripts().status(&caller.cx(), run).await?;
    match ended.state {
        ScriptRunStateOwned::Done => Ok(run),
        ScriptRunStateOwned::Failed { error } => Err(Error::unavailable(error.message.into_inner()).into()),
        _ => Err(Error::unavailable("its script was stopped").into()),
    }
}

/// Whether `report` lists only what the script calls as it comes with the app.
fn is_as_shipped(report: &CheckReportOwned) -> bool {
    let is_known = |path: Option<&str>| path.is_some_and(|path| CALLS.contains(&path));
    !report.more && report.calls.iter().all(|call| is_known(call.path.as_ref().map(|path| path.as_str())))
}
