//! The bench's own eyes: a second client of the server, which records the scene and reads the state after a job.

use crate::Failed;
use exact_units::Bytes;
use rmcp::model::{CallToolRequestParams, ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::RunningService;
use rmcp::{ClientHandler, RoleClient, ServiceExt as _};
use serde_json::{Value, json};
use std::time::Duration;
use sw_mcp::McpFace;

/// What the pipe to the server buffers each way.
const PIPE: Bytes<u16> = Bytes::new(32 * 1024);
/// How often [Looker::until] looks.
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// How long [Looker::until] looks before it gives up.
const LOOK_MAX: Duration = Duration::from_secs(60);

/// The name the bench has among the actors.
struct Named;

impl ClientHandler for Named {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::new(ClientCapabilities::default(), Implementation::new("bench", "1"))
    }
}

/// A client of the server under test, for the bench itself.
pub struct Looker {
    client: RunningService<RoleClient, Named>,
}

impl Looker {
    /// Connects to `face`.
    ///
    /// # Errors
    ///
    /// When the server does not open the session.
    pub async fn connect(face: McpFace) -> Result<Self, Failed> {
        let (server_io, client_io) = tokio::io::duplex(usize::from(PIPE.get()));
        tokio::spawn(async move { face.serve(server_io).await });
        let client = Named.serve(client_io).await.map_err(Failed::at("the bench's own session did not open"))?;
        Ok(Self { client })
    }

    /// What the command at `path` answers under `Ok`, or the bare value of one that answers so.
    ///
    /// # Errors
    ///
    /// When the tool or the command refuses.
    pub async fn call(&self, path: &str, args: Value) -> Result<Value, Failed> {
        let mut told = self.tool("execute", json!({ "path": path, "args": args })).await?;
        if told.get("Err").is_some() {
            return Err(Failed::new(format!("{path} refused: {told}")));
        }
        let done = told.get_mut("Ok").map(Value::take);
        Ok(done.unwrap_or(told))
    }

    /// What the tool `name` answers to `given`.
    ///
    /// # Errors
    ///
    /// When it refuses.
    pub async fn tool(&self, name: &'static str, given: Value) -> Result<Value, Failed> {
        let Value::Object(given) = given else {
            return Err(Failed::new("a call is an object"));
        };
        let asked = CallToolRequestParams::new(name).with_arguments(given);
        let result = self.client.peer().call_tool(asked).await.map_err(Failed::at(format!("{name} got no answer")))?;
        let text = result.content.iter().find_map(|block| block.as_text()).map_or("", |text| text.text.as_str());
        if result.is_error == Some(true) {
            return Err(Failed::new(format!("{name} failed: {text}")));
        }
        serde_json::from_str(text).map_err(Failed::at(format!("{name} answered no JSON")))
    }

    /// [Self::call] until `found` takes something of the answer.
    ///
    /// # Errors
    ///
    /// When the command refuses, or nothing is found within a minute.
    pub async fn until<T>(&self, (path, args): (&str, Value), found: impl Fn(&Value) -> Option<T>) -> Result<T, Failed> {
        let looking = async {
            loop {
                if let Some(it) = found(&self.call(path, args.clone()).await?) {
                    return Ok(it);
                }
                tokio::time::sleep(LOOK_EVERY).await;
            }
        };
        let looked = tokio::time::timeout(LOOK_MAX, looking).await;
        looked.map_err(Failed::at(format!("{path} never showed what was waited for")))?
    }

    /// Every track of the project in front.
    ///
    /// # Errors
    ///
    /// When the list is refused.
    pub async fn tracks(&self) -> Result<Vec<Value>, Failed> {
        let page = self.call("capture.tracks", json!({ "filter": {}, "limit": 100 })).await?;
        Ok(list(&page["tracks"]))
    }
}

/// The entries of the JSON array `value`; none for another value.
pub fn list(value: &Value) -> Vec<Value> {
    value.as_array().cloned().unwrap_or_default()
}

/// The number at the start of a quantity such as `"31 item"`, or of a plain number.
pub fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.split_whitespace().next()?.parse().ok(),
        _ => None,
    }
}
