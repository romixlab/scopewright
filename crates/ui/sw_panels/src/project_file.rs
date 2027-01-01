//! A whole file of the project, read and written part by part as the command API takes it.

use crate::Failed;
use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{Data as _, DataError, NewPartOwned, PART_BYTES_MAX, PartContentOwned, PartWanted, PathError};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

/// The bytes of the file at `path` of the project; `None` when nothing lies there.
///
/// # Errors
///
/// When it cannot be read, or is longer than `len_max`.
pub async fn read_file(api: &Caller, path: &DataPathOwned, len_max: Bytes<u64>) -> Result<Option<Vec<u8>>, Failed> {
    let at = DataRefOwned { place: DataPlaceOwned::Project, path: path.clone() };
    let mut bytes = Vec::new();
    let mut wanted = Some(PartWanted::BytesFrom(Bytes::new(0)));
    while let Some(part) = wanted {
        let part = match api.data().read_file(&api.cx(), at.clone(), part).await {
            Ok(part) => part,
            Err(CallError::Api(DataError::Path { why: PathError::NothingThere })) => return Ok(None),
            Err(why) => return Err(why.into()),
        };
        match &part.content {
            PartContentOwned::Bytes(more) => bytes.extend_from_slice(more),
            PartContentOwned::Text(more) => bytes.extend_from_slice(more.as_bytes()),
            PartContentOwned::Unknown(_) => return Err(Failed::new("the file came in a form this version does not know")),
        }
        if bytes.len() as u64 > len_max.get() {
            return Err(Failed::new(format!("{} is longer than {len_max}", path.0.as_str())));
        }
        wanted = part.next;
    }
    Ok(Some(bytes))
}

/// Puts `bytes` as the file at `path` of the project, one step of its history; unless it may `replace` what lies there, a
/// path in use is refused.
///
/// # Errors
///
/// When it is refused, or the session is gone. The file that lay there is then as it was.
pub async fn put_file(api: &Caller, path: &DataPathOwned, bytes: &[u8], replace: bool) -> Result<(), Failed> {
    let (mut at, mut rest) = (Bytes::new(0), bytes);
    loop {
        // a file without a byte is one empty part
        let (part, after) = rest.split_at(rest.len().min(PART_BYTES_MAX));
        rest = after;
        let content = MaxLen::new(part.to_vec()).map_err(|why| Failed::new(why.to_string()))?;
        let new = NewPartOwned {
            path: path.clone(),
            at,
            content: PartContentOwned::Bytes(content),
            is_last: rest.is_empty(),
            replace,
            whole: (at == Bytes::new(0)).then_some(Bytes::new(bytes.len() as u64)),
        };
        at = api.data().put_file(&api.cx(), new).await?;
        if rest.is_empty() {
            return Ok(());
        }
    }
}
