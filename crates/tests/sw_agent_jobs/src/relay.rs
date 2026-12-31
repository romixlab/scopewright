//! `sw_agent_jobs mcp`: the way from the agent to the bench, as `scopewright mcp` is the way to the app.

use crate::Failed;
use exact_units::Bytes;
use serde_json::Value;
use std::path::Path;
use sw_api::guide::START;
use tokio::io::{AsyncBufReadExt as _, AsyncRead, AsyncWrite, AsyncWriteExt as _, BufReader, duplex, split};

/// What the pipe to the socket's bridge buffers each way.
const PIPE: Bytes<u16> = Bytes::new(32 * 1024);

/// Copies `input` to the bench whose socket is in `sockets` and its answers to `output`, until one ends. With `start` that text
/// stands in place of the guide's start text, so a draft or a broken one is measured without a build of the server.
///
/// # Errors
///
/// When the bench does not answer, or a side is lost.
pub async fn relay<I, O>(sockets: &Path, start: Option<&str>, (mut input, mut output): (I, O)) -> Result<(), Failed>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
{
    let (near, far) = duplex(usize::from(PIPE.get()));
    let (from_bridge, mut to_bridge) = split(near);
    let (bridge_in, bridge_out) = split(far);
    let there = async { tokio::io::copy(&mut input, &mut to_bridge).await.map_err(Failed::at("the agent's side was lost")) };
    let back = async {
        let mut lines = BufReader::new(from_bridge).lines();
        while let Some(line) = lines.next_line().await.map_err(Failed::at("the bench's side was lost"))? {
            let line = start.and_then(|start| replaced(&line, start)).unwrap_or(line);
            let sent = output.write_all(format!("{line}\n").as_bytes()).await;
            sent.map_err(Failed::at("the agent's side was lost"))?;
            output.flush().await.map_err(Failed::at("the agent's side was lost"))?;
        }
        Ok(())
    };
    tokio::select! {
        ended = there => ended.map(|_bytes| ()),
        ended = back => ended,
        ended = sw_serve::bridge(sockets, (None, None), bridge_in, bridge_out) => ended.map_err(Failed::at("the bench does not answer")),
    }
}

/// The message `line` with `start` in place of the guide's start text; `None` for one that does not hold it.
fn replaced(line: &str, start: &str) -> Option<String> {
    let mut message: Value = serde_json::from_str(line).ok()?;
    let told = message.pointer_mut("/result/instructions")?;
    let text = told.as_str()?.replace(START, start);
    *told = Value::String(text);
    Some(message.to_string())
}

#[cfg(test)]
mod tests {
    use super::{START, replaced};
    use serde_json::{Value, json};

    #[test]
    fn only_the_start_text_of_the_first_answer_is_replaced() {
        let first = json!({ "id": 0, "result": { "instructions": format!("In front: project 1.\n\n{START}") } }).to_string();
        let told: Value = serde_json::from_str(&replaced(&first, "Draft.").unwrap()).unwrap();
        assert_eq!(told["result"]["instructions"], "In front: project 1.\n\nDraft.");
        assert_eq!(replaced(&json!({ "id": 1, "result": { "tools": [] } }).to_string(), "Draft."), None);
    }
}
