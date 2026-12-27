//! The waits of the language, `track.next(at_most)` and `session.wait_error(role, at_most)`: no commands, but made of
//! ones that read recorded tracks.

use super::held::Held;
use super::scan::Scan;
use super::words::makes_blocks;
use super::written::written;
use crate::waits::WAIT_ERROR;
use rhai::{Expr, FnCallExpr, Position};
use sw_api_types::Effects;
use sw_script::CommandKind;
use sw_script::check::args::{Written, wrong_count, wrong_time};

/// The wait for the next item of a track or of a stream.
const NEXT: &str = "next";
/// The command that `track.next` asks.
const WAIT_ITEM: &str = "capture.wait_item";

/// Whether `name` is the last name of [WAIT_ERROR].
fn is_wait_error(name: &str) -> bool {
    WAIT_ERROR.rsplit('.').next() == Some(name)
}

/// Whether the function `name` waits for something recorded.
pub fn is_wait(name: &str) -> bool {
    name == NEXT || is_wait_error(name)
}

/// What is wrong with `value` as the longest time of a wait.
fn wrong_at_most(value: &Expr) -> Option<String> {
    match value {
        Expr::StringConstant(..) => Some("`at_most` takes a time, as `q(\"60 s\")`, not a text".to_owned()),
        value => wrong_time("at_most", &written(value)),
    }
}

impl Scan<'_> {
    /// Notes that the text may give a map a function called `name`: then `map.next(..)` may be a call of it.
    pub fn may_make(&mut self, name: &str) {
        self.makes_next |= name == NEXT;
    }

    /// Notes the wait for an error, called with `args`, whose arguments are checked when it `is_certain`.
    pub fn wait_error(&mut self, args: &[Expr], at: Position, is_certain: bool) {
        self.named(at, WAIT_ERROR.to_owned(), Effects::READ);
        if !is_certain {
            return;
        }
        if let Some(wrong) = wrong_count(WAIT_ERROR, &["role", "at_most"], args.len()) {
            self.error(at, wrong);
        } else if let [role, at_most] = args {
            if written(role) != Written::Other {
                self.error(at, "`role` takes a text: the name of a device, a source or a track".to_owned());
            }
            if let Some(wrong) = wrong_at_most(at_most) {
                self.error(at, wrong);
            }
        }
    }

    /// Notes a wait that `name` called on `held` with `args` may be. One on `session` itself is [Scan::wait_error].
    pub fn wait(&mut self, held: &Held, name: &str, args: &[Expr], at: Position) {
        if held.is_unknown && is_wait_error(name) {
            self.unnamed_read(at);
        }
        // a command has no `next`, the stream it opens has
        if name == NEXT && held.direct.is_empty() && self.is_program {
            self.next(held, args, at);
        }
    }

    /// Notes the wait `held.next(..)` with `args`, and what is wrong with it.
    fn next(&mut self, held: &Held, args: &[Expr], at: Position) {
        // the `next` of a noise and its like makes a block: it waits for nothing and reads no track
        if held.is_only_blocks() {
            return;
        }
        // the stream is in the list where it was opened
        if args.len() == 1 && !held.is_only_stream() {
            self.named(at, WAIT_ITEM.to_owned(), Effects::READ);
        }
        // a stream may be asked without a time, and what makes blocks takes what its block is made of
        if self.makes_next || held.is_blocks || (args.is_empty() && held.is_stream) {
            return;
        }
        let wrong = wrong_count(NEXT, &["at_most"], args.len()).or_else(|| args.first().and_then(wrong_at_most));
        if let Some(wrong) = wrong {
            self.error(at, wrong);
        }
    }

    /// What `call` on `held` gives back when that is no function of the text: a stream when it opens one, what makes
    /// blocks for `noise(..)` and its like. It `is_command` when it is nothing else.
    pub fn answered(&self, held: &Held, call: &FnCallExpr, is_command: bool) -> Held {
        let opens = |path: &String| {
            let method = self.table.command(&format!("{path}.{}", call.name));
            match method {
                Some(command) => command.kind == CommandKind::Stream,
                None => call.name == "open" && self.table.command(path).is_some(),
            }
        };
        if is_command && held.direct.iter().all(opens) {
            return Held { is_stream: true, ..Held::default() };
        }
        if makes_blocks(&call.name) && !self.is_method(&call.name) {
            return Held::blocks();
        }
        let mut data = super::chain::data();
        data.is_stream = held.is_unknown || held.direct.iter().any(opens);
        data
    }
}
