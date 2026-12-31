//! The log an agent writes in `stream-json`, counted.

use serde_json::Value;
use std::collections::BTreeMap;

/// Tools that only look for other tools; they are not counted as calls.
const LOOKUPS: [&str; 1] = ["ToolSearch"];

/// What the log of one run says.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Counted {
    /// What the agent started with: the first message.
    pub init: Option<Value>,
    /// Whether a hook ran.
    pub has_hooks: bool,
    /// Calls of tools, those that look for tools left out.
    pub calls: u64,
    /// Calls that were refused or failed: the tool said so, or a command answered `Err`.
    pub refused: u64,
    /// Input tokens over all turns, those read from the cache too.
    pub input: u64,
    /// Output tokens over all turns.
    pub output: u64,
    /// What the agent answered, all of it when it was woken again.
    pub answer: String,
    /// Why the agent did not come to an answer, such as a limit of the login.
    pub problem: Option<String>,
    /// Whether the log came to its end.
    pub is_ended: bool,
    /// The input tokens of each message, for a run that was stopped.
    pub(crate) turns: BTreeMap<String, (u64, u64)>,
}

impl Counted {
    /// The counts of the log `text`, a message a line. Lines that are no message are passed over.
    pub fn of(text: &str) -> Self {
        let mut counted = Self::default();
        for message in text.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok()) {
            counted.take(message);
        }
        if !counted.is_ended {
            counted.input = counted.turns.values().map(|(input, _)| input).sum();
            counted.output = counted.turns.values().map(|(_, output)| output).sum();
        }
        counted
    }

    fn take(&mut self, message: Value) {
        match (message["type"].as_str(), message["subtype"].as_str()) {
            (Some("system"), Some("init")) => self.init = self.init.take().or(Some(message)),
            (Some("system"), Some(subtype)) => self.has_hooks |= subtype.starts_with("hook"),
            (Some("assistant"), _) => self.turn(&message["message"]),
            (Some("user"), _) => {
                let blocks = message["message"]["content"].as_array().into_iter().flatten();
                let refused = blocks.filter(|block| block["type"] == "tool_result" && is_refused(block)).count();
                self.refused += u64::try_from(refused).unwrap_or(u64::MAX);
            }
            (Some("result"), _) => self.end(&message),
            _ => {}
        }
    }

    /// One message of the model, which may come in several lines with the same id.
    fn turn(&mut self, message: &Value) {
        for block in message["content"].as_array().into_iter().flatten() {
            let is_call = block["type"] == "tool_use" && !LOOKUPS.iter().any(|tool| block["name"] == *tool);
            self.calls += u64::from(is_call);
        }
        if let Some(id) = message["id"].as_str() {
            self.turns.insert(id.to_owned(), spent(&message["usage"]));
        }
    }

    /// An end of the agent's work. A command that ends late in the background wakes it again, and then there are two: each tells
    /// what was spent since the one before.
    fn end(&mut self, message: &Value) {
        self.is_ended = true;
        let (input, output) = spent(&message["usage"]);
        self.input += input;
        self.output += output;
        let said = message["result"].as_str().unwrap_or_default();
        if message["is_error"] == true {
            let kind = message["subtype"].as_str().unwrap_or("error");
            self.problem = Some(format!("{kind}: {said}"));
        } else {
            if !self.answer.is_empty() {
                self.answer.push_str("\n\n");
            }
            self.answer.push_str(said);
        }
    }
}

/// The input and output tokens of a `usage`.
fn spent(usage: &Value) -> (u64, u64) {
    let of = |name: &str| usage[name].as_u64().unwrap_or(0);
    (
        of("input_tokens") + of("cache_creation_input_tokens") + of("cache_read_input_tokens"),
        of("output_tokens"),
    )
}

/// Whether the result of a tool says that the call did not do what it was for.
fn is_refused(block: &Value) -> bool {
    let content = &block["content"];
    let first = content.as_str().or_else(|| content[0]["text"].as_str()).unwrap_or_default();
    let told: Value = serde_json::from_str(first).unwrap_or(Value::Null);
    // a batch tells its first refusal in `failed`
    block["is_error"] == true || told.get("Err").is_some() || !told["failed"].is_null()
}

#[cfg(test)]
mod tests {
    use super::Counted;

    const LOG: &str = r#"{"type":"system","subtype":"init","tools":[]}
not a message
{"type":"assistant","message":{"id":"a","usage":{"input_tokens":2,"cache_read_input_tokens":10,"output_tokens":3},"content":[{"type":"tool_use","name":"ToolSearch"}]}}
{"type":"assistant","message":{"id":"a","usage":{"input_tokens":2,"cache_read_input_tokens":10,"output_tokens":3},"content":[{"type":"tool_use","name":"mcp__scopewright__query"}]}}
{"type":"user","message":{"content":[{"type":"tool_result","content":[{"type":"text","text":"{\"Err\":\"NotSeries\"}"}]}]}}
{"type":"assistant","message":{"id":"b","usage":{"input_tokens":1,"cache_creation_input_tokens":5,"output_tokens":4},"content":[{"type":"tool_use","name":"mcp__scopewright__batch"}]}}
{"type":"user","message":{"content":[{"type":"tool_result","content":[{"type":"text","text":"{\"results\":[],\"failed\":null}"}]}]}}
"#;

    #[test]
    fn a_stopped_log_is_counted_by_its_messages() {
        let counted = Counted::of(LOG);
        assert_eq!((counted.calls, counted.refused), (2, 1), "the search for tools is no call");
        assert_eq!((counted.input, counted.output), (18, 7), "a message in two lines counts once");
        assert!(!counted.is_ended && !counted.has_hooks && counted.init.is_some(), "{counted:?}");
    }

    #[test]
    fn a_batch_is_refused_by_its_failed_call() {
        let answer = |failed: &str| {
            let text = format!(r#"{{"results":[],"failed":{failed}}}"#);
            let block = serde_json::json!({ "type": "tool_result", "content": [{ "type": "text", "text": text }] });
            serde_json::json!({ "type": "user", "message": { "content": [block] } }).to_string()
        };
        assert_eq!(Counted::of(&answer("null")).refused, 0);
        assert_eq!(Counted::of(&answer(r#"{"at":0,"Err":"NotSeries"}"#)).refused, 1);
    }

    #[test]
    fn the_end_tells_the_answer_and_all_tokens() {
        let end = r#"{"type":"result","subtype":"success","is_error":false,"result":"Seven.","usage":{"input_tokens":3,"cache_read_input_tokens":40,"output_tokens":9}}"#;
        let counted = Counted::of(&format!("{LOG}{end}"));
        assert_eq!((counted.answer.as_str(), counted.input, counted.output), ("Seven.", 43, 9));
        let again = r#"{"type":"result","subtype":"success","is_error":false,"result":"Still seven.","usage":{"input_tokens":2,"output_tokens":1}}"#;
        let woken = Counted::of(&format!("{LOG}{end}\n{again}"));
        assert_eq!((woken.answer.as_str(), woken.input, woken.output), ("Seven.\n\nStill seven.", 45, 10));
        let limit = r#"{"type":"result","subtype":"success","is_error":true,"result":"limit reached","usage":{}}"#;
        assert_eq!(Counted::of(limit).problem.as_deref(), Some("success: limit reached"));
    }
}
