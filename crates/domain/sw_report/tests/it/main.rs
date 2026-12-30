//! What enters a bug report and what never does.

use sw_api_types::ww_si::Count;
use sw_api_types::{AREA_WIDGETS_MAX, CONTEXT_ROWS_MAX, ContextCellsOwned, ContextFieldOwned, ContextRowOwned, Holds, WidgetContextOwned};
use sw_report::{LOG_BYTES_MAX, LOG_LINES_MAX, NameError, Names, Versions, context, log, values, versions};
use vhrd_report::{App, Kind, Part, Report, UtcSeconds, pack, read};
use ww_api::prelude::MaxLen;

fn names() -> Names {
    Names::new("/home/ada_l", "ada_l", "ada-bench.example.org").expect("all three are named")
}

/// The lines of a part, one text.
fn text(part: &Part) -> String {
    part.body.text().expect("a part of text").into_owned()
}

#[test]
fn a_planted_user_host_and_home_are_not_in_the_log_lines() {
    let planted = [
        "opened /home/ada_l/captures/run.swp",
        "opened file:///home/ada_l/a%20b.swp for ADA_L",
        "ada_l@ada-bench:~$ connected to ada-bench.example.org:9000",
        "Ada-Bench answered; ada_l2 did not; user=ada_l",
        "a panic\nin /home/ada_l",
    ]
    .map(str::to_owned);
    let part = log(&planted, &names());
    let text = text(&part);
    for name in ["ada_l", "ada-bench", "example.org", "/home"] {
        assert!(!text.to_lowercase().contains(name), "{name} is left in: {text}");
    }
    assert!(text.contains("opened ~/captures/run.swp"), "the rest stays: {text}");
    assert!(text.contains("USER@HOST:~$ connected to HOST:9000"), "{text}");
    assert!(part.on, "the lines start switched on");
}

#[test]
fn a_windows_home_is_replaced_however_it_is_written() {
    let names = Names::new(r"C:\Users\Ada Lee", "Ada Lee", "BENCH7").expect("all three are named");
    let lines = [
        r"C:\Users\Ada Lee\x",
        r#""C:\\Users\\Ada Lee\\x""#,
        "c:/users/ada lee/x",
        "file:///C:/Users/Ada%20Lee/x",
    ];
    for line in lines {
        let clean = names.replace(line).to_lowercase();
        assert!(!clean.contains("ada") && !clean.contains("users"), "{line} became {clean}");
    }
    assert_eq!(names.replace("bench7 is up"), "HOST is up");
}

#[test]
fn a_short_name_leaves_other_words_whole() {
    let names = Names::new("/home/al", "al", "pc").expect("all three are named");
    assert_eq!(names.replace("signal of al on pc, /home/alice"), "signal of USER on HOST, /home/alice");
}

#[test]
fn a_name_the_system_does_not_know_is_an_error() {
    assert_eq!(Names::new("/", "ada", "pc"), Err(NameError::NoHome));
    assert_eq!(Names::new("/home/ada", " ", "pc"), Err(NameError::NoUser));
    assert_eq!(Names::new("/home/ada", "ada", ""), Err(NameError::NoHost));
}

#[test]
fn the_newest_log_lines_are_kept() {
    let lines: Vec<String> = (0..LOG_LINES_MAX + 5).map(|n| format!("line {n}")).collect();
    let text_of = text(&log(&lines, &names()));
    assert!(!text_of.contains("line 4\n") && text_of.starts_with("line 5\n"), "the oldest go: {text_of}");
    let long = vec!["x".repeat(LOG_BYTES_MAX / 2); 3];
    assert_eq!(text(&log(&long, &names())).lines().count(), 2, "and no more bytes than the limit");
}

fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn few<T, const MAX: usize>(list: Vec<T>) -> MaxLen<Vec<T>, MAX> {
    MaxLen::new(list).unwrap_or_else(|_| panic!("a few fit"))
}

fn widget(kind: &str, title: &str, holds: Holds) -> WidgetContextOwned {
    let row = ContextRowOwned { cells: few(vec![short("1.5 s"), short("0xA5")]) };
    WidgetContextOwned {
        tile: None,
        kind: short(kind),
        title: short(title),
        source: None,
        holds,
        line: short(&format!("line of {kind}")),
        fields: few(vec![ContextFieldOwned { name: short("Low"), value: short("0x48") }]),
        cells: Some(ContextCellsOwned {
            columns: few(vec![short("Time"), short("Data")]),
            rows: few(vec![row]),
            rows_left_out: Count::new(7),
        }),
    }
}

#[test]
fn values_start_off_and_nothing_of_a_terminal_is_in_either_part() {
    let widgets = [
        widget("event table", "Sensor", Holds::Recorded),
        widget("terminal", "secret title", Holds::Terminal),
        widget("new view", "secret too", Holds::Unknown(9)),
    ];
    let context = context(&widgets, Count::new(0), &names()).expect("there are tiles");
    assert_eq!((context.on, context.kind), (true, Kind::Plain));
    assert_eq!(
        text(&context),
        "event table: Sensor\nterminal\nnew view\n",
        "names of tiles, no value and no terminal's title"
    );

    let values = values(&widgets, &names()).expect("there are values");
    assert_eq!((values.on, values.kind), (false, Kind::Recorded));
    let text = text(&values);
    assert!(text.contains("Low: 0x48") && text.contains("1.5 s\t0xA5") && text.contains("7 more rows"), "{text}");
    assert!(!text.contains("terminal") && !text.contains("new view") && !text.contains("secret"), "{text}");
}

#[test]
fn an_area_over_too_many_widgets_says_how_many_are_missing() {
    let widgets = [widget("event table", "Sensor", Holds::Recorded)];
    let context = context(&widgets, Count::new(3), &names()).expect("there are tiles");
    assert_eq!(text(&context), "event table: Sensor\n3 more widgets were not kept\n");
}

/// Full tables of short rows have more rows than a part of a report may.
#[test]
fn the_values_of_many_full_tables_fit_a_report() {
    let mut table = widget("event table", "Sensor", Holds::Recorded);
    let cells = table.cells.as_mut().expect("it has cells");
    let row = ContextRowOwned { cells: few(vec![short("1"), short("2")]) };
    cells.rows = few(vec![row; CONTEXT_ROWS_MAX]);
    let values = values(&vec![table; AREA_WIDGETS_MAX], &names()).expect("there are values");
    assert!(text(&values).trim_end().ends_with("more lines did not fit"));
    let app = App {
        id: "scopewright".into(),
        version: "1.0.0".into(),
        commit: "unknown".into(),
    };
    let parts = vec![Part { on: true, ..values }];
    pack(&Report { app, time: UtcSeconds(0), parts }).expect("it fits");
}

#[test]
fn a_part_that_is_off_is_not_in_the_file() {
    let widgets = [widget("event table", "Sensor", Holds::Recorded)];
    let parts = [context(&widgets, Count::new(0), &names()), values(&widgets, &names())]
        .into_iter()
        .flatten()
        .collect();
    let app = App {
        id: "scopewright".into(),
        version: "1.0.0".into(),
        commit: "unknown".into(),
    };
    let packed = pack(&Report { app, time: UtcSeconds(0), parts }).expect("it fits");
    let back = read(packed.bytes()).expect("its own file");
    assert_eq!(back.parts.len(), 1);
    assert!(!format!("{back:?}").contains("0x48"), "no recorded value leaves by default");
}

#[test]
fn versions_name_only_what_is_known() {
    let fields = versions(Versions {
        app: "1.0.0".into(),
        commit: "abc".into(),
        system: "Linux".into(),
        gpu: None,
        renderer: Some("Vulkan".into()),
    });
    let names: Vec<&str> = fields.iter().map(|field| field.name.as_str()).collect();
    assert_eq!(names, ["Version", "Commit", "System", "Renderer"]);
}
