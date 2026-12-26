//! A look (SCR-12) in a process of its own, as the app asks it.

use crate::child::{Child, garbled, stopped};
use crate::convert::flat_list;
use crate::words::read_fault;
use eventfull_show_api::{ShownBatchOwned, SummaryOwned};
use std::path::Path;
use std::sync::Arc;
use sw_link::script::{FromScriptOwned, LookSaidOwned, PurposeOwned, ToScriptOwned};
use sw_script::{Fault, FaultKind, Go, Limits, Look, Value};
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// How long a look may take for one batch or one group, and to start. The person waits for it with the plain fields.
const ANSWER_MAX: Millis<u32> = Millis::new(5_000);

/// The look `text` in a process of `program`, which ends when it is dropped.
pub(crate) fn look(
    program: Option<&Path>,
    text: &str,
    limits: &Limits,
    go: Arc<dyn Fn() -> Go + Send + Sync>,
) -> Result<Box<dyn Look>, Fault> {
    let child = Child::start(program, (text, limits, PurposeOwned::Look), || {})?;
    let mut remote = Remote { child: Some(child), go };
    match remote.hear()? {
        FromScriptOwned::Ready => Ok(Box::new(remote)),
        _ => Err(garbled("a look does not start like that")),
    }
}

struct Remote {
    /// `None` once it failed.
    child: Option<Child>,
    go: Arc<dyn Fn() -> Go + Send + Sync>,
}

impl Remote {
    fn child(&mut self) -> Result<&mut Child, Fault> {
        self.child.as_mut().ok_or_else(stopped)
    }

    /// The next message; one that ends the look is its fault.
    fn hear(&mut self) -> Result<FromScriptOwned, Fault> {
        let go = Arc::clone(&self.go);
        match self.child()?.hear_within(ANSWER_MAX, &*go)? {
            FromScriptOwned::Ended { fault: Some(fault) } => Err(read_fault(fault)),
            said => Ok(said),
        }
    }

    /// Asks `question`. The process ends at a fault: nothing of what it says later fits a question.
    fn ask(&mut self, question: &ToScriptOwned) -> Result<LookSaidOwned, Fault> {
        let answered = self.child().and_then(|child| child.say(question)).and_then(|()| self.hear());
        match answered {
            Ok(FromScriptOwned::Look { said }) => Ok(said),
            Ok(_) => Err(self.ended(garbled("a look does not answer that"))),
            Err(fault) => Err(self.ended(fault)),
        }
    }

    fn ended(&mut self, fault: Fault) -> Fault {
        self.child = None;
        fault
    }
}

/// `items` for a message.
fn sent(items: &[Value]) -> Result<sw_link::script::FlatOwned, Fault> {
    let kind = FaultKind::Limit;
    flat_list(items).map_err(|error| Fault { kind, at: None, message: error.to_string() })
}

impl Look for Remote {
    fn show(&mut self, items: Vec<Value>) -> Result<ShownBatchOwned, Fault> {
        match self.ask(&ToScriptOwned::Show { items: sent(&items)? })? {
            LookSaidOwned::Items { shown } if shown.items.len() == items.len() => Ok(shown),
            _ => Err(self.ended(garbled("a look says one thing of each item"))),
        }
    }

    fn summary(&mut self, first: Vec<Value>, count: Count<Item, u64>) -> Result<SummaryOwned, Fault> {
        match self.ask(&ToScriptOwned::Sum { first: sent(&first)?, count })? {
            LookSaidOwned::Summary { summary } => Ok(summary),
            _ => Err(self.ended(garbled("a look gives a summary when it is asked for one"))),
        }
    }
}
