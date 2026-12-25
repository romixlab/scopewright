use super::{Args, Gate};
use crate::Commands;
use std::sync::Arc;
use sw_actors::{Actors, Settings};
use sw_api_types::Effects;
use sw_session_host::{Clock as _, SystemClock, Threads};
use wire_weaver::CallContext;
use wire_weaver::authorize::{Access, Payload, PayloadKind, Place, Resource, Step, Verdict};

/// Whether the gate reads the arguments of a call to `names` that the person makes, which it lets run.
fn reads_args(names: &[&str], effects: Effects) -> bool {
    let clock = Arc::new(SystemClock::new());
    let actors = Actors::new("bench", Settings::default(), clock.now()).expect("the person joins");
    let gate = Gate::new(Commands::new(Arc::new(actors), clock, Arc::new(Threads), [7; 16]).process.clone());
    let steps: Vec<Step<'_>> = names.iter().map(|name| Step::new(name, 0, None, effects, None)).collect();
    let place = Place::Absolute(vec![0; names.len()]);
    let resource = Resource::new(Access::Call, &place, None, false, Some(&steps), None)
        .with_payload(Some(Payload::wire(PayloadKind::Args, &[1, 2, 3])));
    let args = Args::of(&resource);
    let verdict = gate.ruled(&CallContext::local(), (&resource, &args));
    assert!(matches!(verdict, Verdict::Allow | Verdict::AllowFor(_)), "{names:?} runs");
    args.read.get().is_some()
}

#[test]
fn a_call_that_runs_at_once_never_writes_its_arguments_out() {
    assert!(!reads_args(&["capture", "append"], Effects::EDIT), "a thousand items stay as they came");
    assert!(reads_args(&["session", "exports", "preview"], Effects::READ), "the format tells the program");
}
