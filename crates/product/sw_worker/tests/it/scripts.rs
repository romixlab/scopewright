//! Scripts in the worker's program, as the app runs them: each kind once, and texts that take all they can get. Those
//! must end their own process and leave this one, which stands for the app, as it was. Such a text runs here alone,
//! never in the tests of `sw_script_rhai`: there the language runs in the test's own process, which nothing limits.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use sw_api_types::SessionTime;
#[cfg(target_os = "linux")]
use sw_decode_api::{Decoded, Input, Span};
use sw_script::{FakeHost, FakeSamples, Fault, FaultKind, Go, Host, Language, Limits, MadeData, Samples, Steps, Value};
use sw_script_process::Processes;
use sw_script_rhai::Rhai;
#[cfg(target_os = "linux")]
use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
use ww_si::{Count, Nanos};
#[cfg(target_os = "linux")]
use ww_uart::RxChunkOwned;

fn processes() -> Processes {
    Processes::new(Arc::new(Rhai), Some(PathBuf::from(super::PROGRAM)))
}

fn run(text: &str, host: &Arc<FakeHost>) -> Result<(), Fault> {
    let host: Arc<dyn Host> = host.clone();
    processes().run(text, &host, &Limits::default())
}

fn at(ms: i64) -> SessionTime {
    SessionTime::new(Nanos::new(ms * 1_000_000))
}

/// 3.3 V in every other 100 ms, a sample each millisecond.
fn rail() -> Arc<dyn Samples> {
    let level = |ms: i64| if ms / 100 % 2 == 1 { 3.3 } else { 0.0 };
    Arc::new(FakeSamples {
        unit: "V".to_owned(),
        samples: (0..500).map(|ms| (at(ms), level(ms))).collect(),
    })
}

fn analyse(text: &str, limits: &Limits) -> Result<Vec<sw_script::MadeTrack>, Fault> {
    processes().analyse(text, &rail(), &Value::Unit, limits, Arc::new(|| Go::On))
}

#[test]
fn a_program_calls_the_app_and_prints() {
    let host = Arc::new(FakeHost::default());
    run("print(1 + 2); sleep(q(\"1 s\")); print(\"done\");", &host).expect("it runs");
    assert_eq!(host.lines(), ["3", "done"]);
}

#[test]
fn a_stream_and_a_track_end_in_the_process_too() {
    let host = Arc::new(FakeHost::default());
    host.stream("scripts.follow", [Value::Integer(7)]);
    host.answer("capture.wait_item", Ok(Value::Text("Ended".to_owned())));
    let text = r#"
let rx = scripts.follow(1);
print(rx.next(q("1 s")));
print(rx.next(q("1 s")));
let run = #{ record: from_hex("ec1532f097f7600a6cfc4ea357d61933"), nonce: 506381209866536711 };
let track = #{ run: run, track: "10494662206438248775" };
print(track.next(q("1 s")));"#;
    run(text, &host).expect("it runs");
    assert_eq!(host.lines(), ["7", "Ended", "Ended"]);
}

#[test]
fn an_error_of_a_program_keeps_its_line() {
    let host = Arc::new(FakeHost::default());
    let fault = run("let a = 1;\nthrow \"no answer\";", &host).expect_err("it throws");
    assert_eq!((fault.kind, fault.at.map(|at| at.line)), (FaultKind::Script, Some(2)), "{fault}");
    assert!(fault.message.contains("no answer"), "{fault}");
}

#[test]
fn a_stop_ends_a_program_that_computes_after_its_on_end() {
    let host = Arc::new(FakeHost::default());
    host.stop_after(Steps::new(100_000));
    let fault = run("on_end(|| print(\"off\")); loop { }", &host).expect_err("it is stopped");
    assert_eq!(fault.kind, FaultKind::Stopped, "{fault}");
    assert_eq!(host.lines(), ["off"]);
}

#[test]
fn an_analysis_reads_the_samples_and_makes_tracks() {
    let text = r#"
fn analyse(input, settings) {
    let mean = track("mean", input.unit);
    let on = track("on");
    for edge in input.edges(input.start, input.end, 1.0) {
        if edge.rising { on.item(edge.at, edge.at, "on", #{}); }
    }
    mean.put(input.start, input.mean(input.start, input.end));
}"#;
    let tracks = analyse(text, &Limits::default()).expect("it runs");
    let [mean, on] = tracks.as_slice() else {
        panic!("two tracks: {tracks:?}")
    };
    assert!(
        matches!(&mean.data, MadeData::Series { unit, points, .. } if unit == "V" && points.len() == 1),
        "{mean:?}"
    );
    assert!(matches!(&on.data, MadeData::Items(items) if items.len() == 2), "{on:?}");
}

/// The items of a look: each has a name.
fn named(names: &[&str]) -> Vec<Value> {
    let item = |name: &&str| Value::Map(vec![("title".to_owned(), Value::Text((*name).to_owned()))]);
    names.iter().map(item).collect()
}

#[test]
fn a_look_answers_again_and_again_and_ends_at_its_error() {
    let text = r#"
fn show(item) { if item.title == "bad" { throw "no such item"; } #{ label: item.title, colour: "teal" } }
fn summary(items, count) { [["all", count], ["first", items[0].title]] }"#;
    let mut look = processes().look(text, &Limits::default(), Arc::new(|| Go::On)).expect("it is a look");
    for names in [&["a", "b"][..], &["c"]] {
        let shown = look.show(named(names)).expect("they are shown");
        let labels: Vec<_> = shown.items.iter().map(|item| item.label.as_str()).collect();
        assert_eq!(labels, names);
    }
    let summary = look.summary(named(&["a"]), Count::new(9_000)).expect("a summary");
    let rows: Vec<_> = summary.rows.iter().map(|row| (row.name.as_str(), row.value.as_str())).collect();
    assert_eq!(rows, [("all", "9000"), ("first", "a")]);
    let fault = look.show(named(&["a", "bad"])).expect_err("it throws");
    assert!(fault.message.contains("no such item"), "{fault}");
    look.show(named(&["a"])).expect_err("its process ended");
}

#[test]
fn a_look_that_loops_or_takes_all_memory_is_a_fault() {
    for body in ["loop { }", "let a = [0]; loop { a += a; }", "let a = \"x\"; loop { a += a; }"] {
        let text = format!("fn show(item) {{ {body} }}");
        let mut look = processes().look(&text, &Limits::default(), Arc::new(|| Go::On)).expect("it is a look");
        look.show(named(&["a"])).expect_err("it ends");
    }
}

#[test]
fn an_analysis_tells_its_settings() {
    let text = "fn settings() { #{ level: 1.5 } } fn analyse(input, settings) { }";
    let settings = processes().settings(text, &Limits::default(), Arc::new(|| Go::On)).expect("they are told");
    assert_eq!(settings, Value::Map(vec![("level".to_owned(), Value::Float(1.5))]));
}

/// Most bytes this process may grow by while a script takes all it can. The script's own limit is 256 MB.
const GROWTH_MAX: u64 = 100_000_000;

/// The most memory this process ever had, in bytes.
#[cfg(target_os = "linux")]
fn peak() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").expect("Linux tells it");
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:")).expect("the peak");
    let kib = line.trim().trim_end_matches(" kB").parse::<u64>().expect("a number");
    kib * 1_024
}

/// Runs `body` as a program, an analysis and a decoder's `start`. Each must end by itself or with a fault that says
/// why, and the app must not grow with it. Gives the faults.
#[cfg(target_os = "linux")]
#[track_caller]
fn takes_all(body: &str) -> Vec<Option<Fault>> {
    takes_all_with("", body)
}

/// As [takes_all], with `functions` beside the body.
#[cfg(target_os = "linux")]
#[track_caller]
fn takes_all_with(functions: &str, body: &str) -> Vec<Option<Fault>> {
    let before = peak();
    let host = Arc::new(FakeHost::default());
    let mut ends = vec![run(&format!("{functions} {body}"), &host).err()];
    ends.push(analyse(&format!("{functions} fn analyse(input, settings) {{ {body} }}"), &Limits::default()).err());
    let text = format!("{functions} fn feed(item, out) {{ {body} }}");
    ends.push(decode(&text));
    for fault in ends.iter().flatten() {
        assert!(matches!(fault.kind, FaultKind::Died | FaultKind::Limit), "{fault:?}");
        assert!(!fault.message.is_empty(), "it says why");
    }
    let grown = peak().saturating_sub(before);
    assert!(grown < GROWTH_MAX, "the app grew by {grown} bytes");
    // and the next run is as if nothing had been
    run("print(1);", &host).expect("it runs");
    ends
}

/// How the decoder `text` ends after one item.
#[cfg(target_os = "linux")]
fn decode(text: &str) -> Option<Fault> {
    let kind = match processes().decoder("all", text, &Limits::default(), Arc::new(|| Go::On)) {
        Ok(kind) => kind,
        Err(fault) => return Some(fault),
    };
    let mut decoder = kind.make(&[]).expect("it is made");
    let bytes = MaxLen::new(vec![1, 2, 3]).expect("a chunk");
    let item = RxChunkOwned { end: None, flags: None, bytes }.to_ww_bytes_owned().expect("it encodes");
    let span = Span { start: Nanos::new(1), end: Nanos::new(1) };
    assert!(
        decoder.feed(Input { port: "in", span, item: &item }, &mut Vec::<Decoded>::new()).is_ok(),
        "it is an item"
    );
    decoder.stopped().map(|message| Fault { kind: FaultKind::Died, at: None, message })
}

/// Feeds `kind` 1,000 chunks, every tenth no chunk, with gaps between; gives what it wrote and refused.
#[cfg(target_os = "linux")]
fn feed_all(kind: sw_decode_api::DecoderKind) -> (Vec<sw_link::PutOwned>, u64) {
    let work = |index: u16| {
        let at = Nanos::new(i64::from(index));
        let bytes = MaxLen::new(index.to_le_bytes().to_vec()).expect("a chunk");
        let chunk = RxChunkOwned { end: None, flags: None, bytes }.to_ww_bytes_owned().expect("it encodes");
        let item = MaxLen::new(if index.is_multiple_of(10) { Vec::new() } else { chunk }).expect("an item");
        match index % 77 {
            76 => sw_link::WorkOwned::Gap { port: 0, lost: None },
            _ => sw_link::WorkOwned::Item { port: 0, start: at, end: at, item },
        }
    };
    let mut engine = sw_link::Engine::new(Arc::new(kind), &[]).expect("it is made");
    let (mut puts, mut refused) = (Vec::new(), 0);
    for batch in (0..1_000).map(work).collect::<Vec<_>>().chunks(sw_link::BATCH_MAX) {
        let mut rest = batch;
        while !rest.is_empty() {
            let (step, left) = engine.feed_part(rest).expect("it goes on");
            puts.extend(step.puts.into_inner());
            refused += step.refused.get();
            assert!(left.len() < rest.len(), "it took one at least");
            rest = left;
        }
    }
    puts.extend(engine.finish().expect("it ends").puts.into_inner());
    (puts, refused)
}

/// The second text writes so much that a batch takes several steps.
#[cfg(target_os = "linux")]
#[test]
fn a_decoder_makes_the_same_in_its_process_as_in_the_app() {
    for text in [
        "fn feed(item, out) { out.put(item, `a${item.data}`, #{ ok: true }); }",
        "fn feed(item, out) { for i in 0..400 { out.put(item, `${i} of ${item.data}`, #{ ok: true }); } }",
    ] {
        let made =
            |language: &dyn Language| feed_all(language.decoder("one", text, &Limits::default(), Arc::new(|| Go::On)).expect("a decoder"));
        let (here, there) = (made(&Rhai), made(&processes()));
        assert!(here.0.len() >= 800, "it wrote {} items", here.0.len());
        assert!(here.1 > 0, "some are no chunks");
        assert!(here == there, "{} and {} items, {} and {} refused", here.0.len(), there.0.len(), here.1, there.1);
    }
}

/// The process of each of the three must have died of its memory.
#[cfg(target_os = "linux")]
#[track_caller]
fn all_end(body: &str) {
    all_die(takes_all(body));
}

#[cfg(target_os = "linux")]
#[track_caller]
fn all_die(ends: Vec<Option<Fault>>) {
    for fault in ends {
        let fault = fault.expect("each kind ends with a fault");
        assert!(fault.message.contains("memory"), "{fault:?}");
    }
}

/// P2482#24dec-0131
#[cfg(target_os = "linux")]
#[test]
fn lists_put_in_place_end_the_process() {
    all_end("let big = []; big.pad(90_000, 0); let all = []; all.pad(1_000, 0); for i in 0..1_000 { all[i] = big; all[i][0] = i; }");
    all_end(
        "let big = []; big.pad(90_000, 0); let all = #{ inner: [] }; all.inner.pad(1_000, 0); \
         for i in 0..1_000 { all.inner[i] = big; all.inner[i][0] = i; }",
    );
}

/// The language measures a value where a function makes it, not where one grows in its place.
#[cfg(target_os = "linux")]
#[test]
fn a_value_that_grows_in_its_place_ends_the_process() {
    for text in [
        "let list = [1]; loop { list.push(list); }",
        "let list = [1]; loop { list += list; }",
        "let bytes = blob(8); loop { bytes += bytes; }",
        "let text = \"0123456789\"; loop { text += text; }",
        "let map = #{}; let i = 0; loop { map[i.to_string()] = i; i += 1; }",
    ] {
        let ends = takes_all(text);
        assert!(ends.iter().all(Option::is_some), "{text}: {ends:?}");
    }
}

/// P2482#24dec-0225
#[cfg(target_os = "linux")]
#[test]
fn a_replace_that_makes_gigabytes_ends_the_process() {
    all_end(
        "let text = \"a\"; while text.len() < 500_000 { text += text; } \
         let by = \"b\"; while by.len() < 500_000 { by += by; } text.replace(\"a\", by);",
    );
}

/// P2482#24dec-0225d
#[cfg(target_os = "linux")]
#[test]
fn values_of_one_expression_end_the_process() {
    let names: Vec<_> = (0..100).map(|index| format!("a{index}")).collect();
    let mut call = "0".to_owned();
    for _ in 0..6 {
        call = format!("f({}, {call})", vec!["l()"; 99].join(", "));
    }
    let functions = format!("fn l() {{ let a = []; a.pad(49_000, []); a }} fn f({}) {{ 1 }}", names.join(", "));
    all_die(takes_all_with(&functions, &format!("{call};")));
}

/// P2482#24dec-0541
#[cfg(target_os = "linux")]
#[test]
fn values_nested_thousands_deep_leave_the_app_alive() {
    takes_all("let a = []; for i in 0..5_000 { a = [a]; }");
    takes_all("let a = #{}; for i in 0..5_000 { a = #{ a: a }; }");
}

/// P2482#23dec-2254
#[cfg(target_os = "linux")]
#[test]
fn closures_that_hold_themselves_end_the_process() {
    all_end("for i in 0..1_000 { let big = []; big.pad(90_000, i); let f = 0; f = || [f, big]; }");
}

#[test]
fn many_runs_at_once_each_have_their_process() {
    let done = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for index in 0..8 {
            let done = &done;
            scope.spawn(move || {
                let host = Arc::new(FakeHost::default());
                run(&format!("print({index});"), &host).expect("it runs");
                assert_eq!(host.lines(), [index.to_string()]);
                done.fetch_add(1, Ordering::Relaxed);
            });
        }
    });
    assert_eq!(done.into_inner(), 8);
}

/// The shortest of 20 times that `work` takes: another program on the machine makes some longer, none shorter.
fn fastest(mut work: impl FnMut()) -> Duration {
    let took = (0..20).map(|_| {
        let before = Instant::now();
        work();
        before.elapsed()
    });
    took.min().unwrap_or_default()
}

/// What a script costs beside its own work; `cargo test --release ... -- --ignored --nocapture` prints it.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement, not a check"]
fn what_a_process_costs() {
    let host = Arc::new(FakeHost::default());
    let start = fastest(|| run("", &host).expect("it runs"));
    let with_calls = fastest(|| run("for i in 0..1_000 { now(); }", &host).expect("it runs"));
    println!("start of a run {start:?}, a call {:?}", with_calls.saturating_sub(start) / 1_000);

    let bytes = MaxLen::new(vec![1, 2, 3]).expect("a chunk");
    let item = RxChunkOwned { end: None, flags: None, bytes }.to_ww_bytes_owned().expect("it encodes");
    let span = Span { start: Nanos::new(1), end: Nanos::new(1) };
    for (name, language) in [("in this process", &Rhai as &dyn Language), ("in its own", &processes())] {
        let kind = language
            .decoder("one", "fn feed(item, out) { }", &Limits::default(), Arc::new(|| Go::On))
            .expect("a decoder");
        let mut decoder = kind.make(&[]).expect("it is made");
        let took = fastest(|| {
            let mut left = 1_000;
            while left > 0 {
                let inputs = vec![Input { port: "in", span, item: &item }; left.min(sw_link::BATCH_MAX)];
                left -= decoder.feed_many(&inputs, &mut Vec::<Decoded>::new()).taken.get() as usize;
            }
        });
        println!("an item of a decoder {name}: {:?}", took / 1_000);
    }

    let samples: Vec<_> = (0..10_000_000_i64).map(|i| (SessionTime::new(Nanos::new(i * 1_000)), (i % 1_000) as f64)).collect();
    let input: Arc<dyn Samples> = Arc::new(FakeSamples { unit: "V".to_owned(), samples });
    let text = "fn analyse(input, settings) { let t = track(\"t\", \"V\"); let w = (input.end - input.start) / 10; \
                for i in 0..10 { let from = input.start + w * i; t.put(from, input.mean(from, from + w)); } }";
    for (name, language) in [("in this process", &Rhai as &dyn Language), ("in its own", &processes())] {
        let before = Instant::now();
        let tracks = language
            .analyse(text, &input, &Value::Unit, &Limits::default(), Arc::new(|| Go::On))
            .expect("it runs");
        println!("an analysis of 10 M samples {name}: {:?}, {} tracks", before.elapsed(), tracks.len());
    }
}

/// P2482#24dec-1041b
#[test]
fn a_call_longer_than_a_message_is_an_error_the_script_can_catch() {
    let text = r#"
on_end(|| print("off"));
let text = "0123456789abcdef";
while text.len() < 500_000 { text += text; }
let texts = [];
for i in 0..70 { texts.push(0); }
for i in 0..70 { texts[i] = text; }
try { session.new(texts); } catch (error) { print(error); }
print("goes on");
session.new(texts);"#;
    let host = Arc::new(FakeHost::default());
    let fault = run(text, &host).expect_err("nobody catches the second one");
    assert_eq!(fault.kind, FaultKind::Script, "{fault}");
    let lines = host.lines();
    assert!(lines.len() == 3 && lines[0].contains("too much at once"), "{lines:?}");
    assert_eq!(lines[1..], ["goes on", "off"]);
}

/// Makes `text`, 640,000 bytes long.
const LONG_TEXT: &str = r#"let text = "0123456789"; while text.len() < 600_000 { text += text; }"#;

#[test]
fn many_arguments_longer_than_a_message_are_an_error_and_on_end_runs() {
    let arguments = ["text"; 60].join(", ");
    let text = format!(r#"on_end(|| print("off")); {LONG_TEXT} session.new({arguments}); print("goes on");"#);
    let host = Arc::new(FakeHost::default());
    let fault = run(&text, &host).expect_err("the call is too long");
    assert_eq!(fault.kind, FaultKind::Script, "{fault}");
    assert_eq!(host.lines(), ["off"]);
}

#[test]
fn a_long_call_within_a_message_goes_through() {
    let text =
        format!("{LONG_TEXT} let list = []; list.pad(20, 0); for i in 0..20 {{ list[i] = text; }} session.new(list); print(\"goes on\");");
    let host = Arc::new(FakeHost::default());
    run(&text, &host).expect("it runs");
    assert_eq!(host.lines(), ["goes on"]);
}

#[test]
fn settings_longer_than_a_value_may_be_are_an_error() {
    let text = format!(
        "fn settings() {{ {LONG_TEXT} let list = []; list.pad(60, 0); for i in 0..60 {{ list[i] = text; }} #{{ all: list }} }} fn analyse(input, settings) {{ }}"
    );
    let told = processes().settings(&text, &Limits::default(), Arc::new(|| Go::On));
    let fault = told.map(drop).expect_err("they are too long");
    assert_eq!(fault.kind, FaultKind::Limit, "{fault}");
}
