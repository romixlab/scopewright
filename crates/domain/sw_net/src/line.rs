//! A packet in one line: who, whom, what.

use crate::input;
use core::fmt;
use sw_dissect::{Dissector, Field, Place, Segment, Sink, Value, dissect};
use sw_net_items::{Frame, StreamNumber, TroubleKind};

/// A packet in one line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Line {
    /// Who sent it: the address of the innermost layer that has one; empty where none was read.
    pub source: String,
    /// Whom it is for, as `source`.
    pub destination: String,
    /// The innermost layer that was read, else what its bytes begin with.
    pub protocol: String,
    /// What it says in a few words.
    pub info: String,
    /// Something in it is wrong or missing.
    pub is_damaged: bool,
}

impl Line {
    /// The line of `frame`.
    pub fn of(frame: &Frame<'_>) -> Self {
        let mut told = Told { line: Self::default(), trouble: None };
        dissect(input(frame), &mut told);
        let Told { mut line, trouble } = told;
        if line.protocol.is_empty() {
            line.protocol = frame.link.to_string();
        }
        if line.info.is_empty() {
            line.info = trouble.unwrap_or_else(|| format!("{} B", frame.length.get()));
        }
        line
    }
}

struct Told {
    line: Line,
    /// The first thing that is wrong.
    trouble: Option<String>,
}

impl Sink for Told {
    fn enter(&mut self, dissector: &'static Dissector, _: usize) {
        dissector.title.clone_into(&mut self.line.protocol);
    }

    fn field(&mut self, field: &'static Field, _: Place, value: Value<'_>) {
        if !matches!(value, Value::Mac(_) | Value::Ipv4(_) | Value::Ipv6(_) | Value::Text(_)) {
            return;
        }
        if field.name.ends_with(".src") {
            self.line.source = value.text(field.kind);
        } else if field.name.ends_with(".dst") {
            self.line.destination = value.text(field.kind);
        }
    }

    fn segment(&mut self, segment: &Segment) -> Option<StreamNumber> {
        let flags = segment.flags.map_or_else(String::new, |flags| format!(" [{flags}]"));
        self.line.info = format!("{} > {}{flags}, {} B", segment.from.port, segment.to.port, segment.length.get());
        None
    }

    fn summary(&mut self, text: fmt::Arguments<'_>) {
        self.line.info = text.to_string();
    }

    fn trouble(&mut self, layer: &'static str, kind: TroubleKind, _: usize) {
        self.line.is_damaged = true;
        self.trouble.get_or_insert_with(|| format!("{layer}: {kind}"));
    }
}
