//! An import put into the project: its files, the pose set of the robot, and the view on it.

use crate::ROBOT_VIEW;
use sw_api::Caller;
use sw_api::sw_data_api::{Data as _, NewPartOwned, PART_BYTES_MAX, PartContentOwned};
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_poses_api::Poses as _;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, WidgetSourceOwned};
use sw_panels::Failed;
use sw_poses::import::{Look, Put, Said};
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// `path` as a command takes it.
fn data_path(path: &str) -> Result<DataPathOwned, Failed> {
    let named = MaxLen::new(path.to_owned()).map(DataPathOwned);
    named.map_err(|_long| Failed::new(format!("the path {path} is too long")))
}

/// Puts the files of `look` into the project as the robot `name`, makes a pose set of the same name for it, and shows that; why
/// it is in the project and does not show, if so.
///
/// # Errors
///
/// Why it is not in the project, or not whole: then how many files are there.
pub(crate) async fn take_in(api: &Caller, look: &Look, (name, said): (&str, Said)) -> Result<Option<Failed>, Failed> {
    let puts = look.puts(name, said);
    for (done, put) in puts.iter().enumerate() {
        if let Err(why) = put_file(api, put).await {
            let there = format!("{done} of its {} files are in the project, and an undo takes back each", puts.len());
            return Err(Failed::new(format!("{}: {why}. {there}", put.path)));
        }
    }
    let set = MaxLen::new(name.to_owned()).map_err(|why| Failed::new(why.to_string()))?;
    let robot = data_path(&look.robot_path(name))?;
    api.poses().make(&api.cx(), set, robot).await?;
    Ok(show(api, name).await.err())
}

/// Puts one file into the project; a path in use is refused.
async fn put_file(api: &Caller, put: &Put<'_>) -> Result<(), Failed> {
    let path = data_path(&put.path)?;
    let (mut at, mut rest) = (0_u64, &*put.bytes);
    loop {
        // a file without a byte is one empty part
        let (part, after) = rest.split_at(rest.len().min(PART_BYTES_MAX));
        rest = after;
        let content = MaxLen::new(part.to_vec()).map_err(|why| Failed::new(why.to_string()))?;
        let new = NewPartOwned {
            path: path.clone(),
            at: Bytes::new(at),
            content: PartContentOwned::Bytes(content),
            is_last: rest.is_empty(),
            replace: false,
            whole: (at == 0).then_some(Bytes::new(put.bytes.len() as u64)),
        };
        at = api.data().put_file(&api.cx(), new).await?.get();
        if rest.is_empty() {
            return Ok(());
        }
    }
}

/// Brings the view on the pose set `name` to the front, else opens one.
async fn show(api: &Caller, name: &str) -> Result<(), Failed> {
    let cx = api.cx();
    let path = sw_poses::kept::path_of(name).map_err(|why| Failed::new(why.to_string()))?;
    let path = data_path(&path)?;
    let source = WidgetSourceOwned::Data(DataRefOwned { place: DataPlaceOwned::Project, path });
    let open = api.layouts().widgets(&cx).await?.into_inner();
    let there = open
        .into_iter()
        .find(|widget| widget.kind.as_str() == ROBOT_VIEW && widget.source.as_ref() == Some(&source));
    if let Some(there) = there {
        return api.layouts().reveal(&cx, there).await.map_err(Failed::from);
    }
    let kind = MaxLen::new(ROBOT_VIEW.to_owned()).map_err(|why| Failed::new(why.to_string()))?;
    let opened = api.layouts().open_widget(&cx, kind, Some(source), None, None, None).await;
    opened.map(drop).map_err(Failed::from)
}
