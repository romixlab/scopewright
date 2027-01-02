//! The files that calls of agents on another PC may read, until each reads its own (AI-32): see [crate::far_reads].

use std::collections::VecDeque;
use std::path::PathBuf;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::CallContext;

/// Most files kept for calls on their way to their commands; one more drops the oldest, whose command then gets none.
const LEAVES_MAX: usize = 256;

/// The file outside the app's folders that a call reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Reading {
    /// The path as the call names it.
    pub(crate) named: String,
    /// The file that is, its links resolved.
    pub(crate) file: PathBuf,
}

/// The files the calls that run may read, from the gate to their commands, the oldest first.
#[derive(Debug, Default)]
pub(crate) struct Leaves(VecDeque<(Caller, Reading)>);

/// The connection a call came on, and its trace.
pub(crate) type Caller = (u32, Option<[u8; 16]>);

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn caller(cx: &CallContext) -> Caller {
    (cx.connection.0, cx.trace.map(|trace| trace.trace_id.0))
}

impl Leaves {
    /// Lets the call of `cx` read the file of `reading`.
    pub(crate) fn put(&mut self, cx: Caller, reading: Reading) {
        if self.0.len() >= LEAVES_MAX {
            self.0.pop_front();
        }
        self.0.push_back((cx, reading));
    }

    /// The file the call of `cx` may read where it names `path`; taken out. The newest of several.
    #[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a page reads no file by its path"))]
    pub(crate) fn take(&mut self, cx: Caller, path: &str) -> Option<PathBuf> {
        let at = self.0.iter().rposition(|(by, reading)| *by == cx && reading.named == path)?;
        self.0.remove(at).map(|(_, reading)| reading.file)
    }
}

#[cfg(test)]
mod tests {
    use super::{Leaves, Reading};
    use std::path::PathBuf;

    #[test]
    fn a_file_is_given_once_to_the_call_that_asked() {
        let mut leaves = Leaves::default();
        let reading = |file: &str| Reading { named: "/lab/link".to_owned(), file: PathBuf::from(file) };
        leaves.put((4, None), reading("/lab/run.csv"));
        assert_eq!(leaves.take((5, None), "/lab/link"), None, "of another caller");
        assert_eq!(leaves.take((4, Some([1; 16])), "/lab/link"), None, "of another call");
        assert_eq!(leaves.take((4, None), "/lab/other"), None, "of another path");
        assert_eq!(leaves.take((4, None), "/lab/link"), Some(PathBuf::from("/lab/run.csv")));
        assert_eq!(leaves.take((4, None), "/lab/link"), None);
        for _ in 0..=super::LEAVES_MAX {
            leaves.put((4, None), reading("/lab/run.csv"));
        }
        assert_eq!(leaves.0.len(), super::LEAVES_MAX);
    }
}
