//! A run's output as its reader is told it: one on another PC reads the name of the file that holds a long output, not
//! its place on this one (AI-32).

use crate::process::Process;
use crate::reaching::hides_paths;
use sw_script::Follow;
use sw_script_api::{OutputLineOwned, OutputPageOwned, ScriptRunEventOwned};
use wire_weaver::CallContext;
use wire_weaver::call::ItemStream;
use ww_api::prelude::MaxLen;

/// The caller lines are told to.
pub(super) struct Reader {
    /// The folder of the files of long outputs, left out of each line; `None` for a caller on this PC.
    left_out: Option<String>,
}

impl Reader {
    /// The caller of `cx`.
    pub(super) fn to(process: &Process, cx: &CallContext) -> Self {
        let folder = process.script_output().filter(|_| hides_paths(process, cx));
        let left_out = folder.map(|folder| format!("{}{}", folder.display(), std::path::MAIN_SEPARATOR));
        Self { left_out }
    }

    pub(super) fn page(&self, page: OutputPageOwned) -> OutputPageOwned {
        let OutputPageOwned { lines, next } = page;
        let lines = lines.into_inner().into_iter().map(|line| self.line(line)).collect();
        OutputPageOwned { lines: MaxLen::new(lines).expect("as many as before"), next }
    }

    /// The events of `follow` as a stream.
    pub(super) fn events(self, follow: Follow) -> ItemStream<ScriptRunEventOwned> {
        Box::pin(futures_lite::stream::unfold((self, follow), |(reader, mut follow)| async move {
            let event = match follow.next().await? {
                ScriptRunEventOwned::Printed(line) => ScriptRunEventOwned::Printed(reader.line(line)),
                other => other,
            };
            Some((Ok(event), (reader, follow)))
        }))
    }

    fn line(&self, line: OutputLineOwned) -> OutputLineOwned {
        let Some(folder) = self.left_out.as_ref().filter(|folder| line.text.contains(folder.as_str())) else {
            return line;
        };
        let text = MaxLen::new(line.text.replace(folder.as_str(), "")).expect("shorter than before");
        OutputLineOwned { text, ..line }
    }
}
