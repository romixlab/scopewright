//! S-parameters and Smith charts of made Touchstone files, whose impedances, gains and circles are worked out by hand.

use crate::Made;
use crate::timing::{is_near, number};
use serde_json::json;
use sw_chart_tracks::{
    ChartKind, Circle, Figure, NetworkEnd, NetworkProblem, NetworkView, NoChart, RadioError, ReadError, Spec, chart_of_file, offers_of,
};
use ve_chart::Plane;

/// A load of 30 + 40j ohms at 1 GHz, 150 ohms at 2 GHz and 30 - 40j ohms at 3 GHz.
const LOAD: &str = "! made\n# GHz S RI R 50\n1 0 0.5\n2 0.5 0\n3 0 -0.5\n";
/// An amplifier matched to 50 ohms that passes a little back: K is 2.6, and its highest gain is 4.
const AMPLIFIER: &str = "# GHz S RI R 50\n1 0 0 2 0 0.1 0 0 0\n2 0 0 2 0 0.1 0 0 0\n";

/// The file `name` with `text`, in a folder of its own.
struct Kept {
    _folder: tempfile::TempDir,
    path: String,
}

impl Kept {
    fn new(name: &str, text: &str) -> Self {
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join(name);
        std::fs::write(&path, text).expect("written");
        let path = path.to_str().expect("text").to_owned();
        Self { _folder: folder, path }
    }

    fn spec(&self, kind: ChartKind) -> Spec {
        Spec::of_file(kind, self.path.as_str())
    }
}

/// What the network of `spec` is refused for.
fn refused(spec: &Spec) -> NetworkProblem {
    match chart_of_file(spec) {
        Err(NoChart::Radio(RadioError::Network(why))) => why,
        other => panic!("{other:?}"),
    }
}

/// How many layers each pane of `figure` gets while `place` is pointed at.
fn added(figure: &Figure, place: usize) -> Vec<usize> {
    let marked = figure.marked_with(&[], Some(place));
    let panes = marked.chart.panes.iter().zip(&figure.chart.panes);
    panes.map(|(with, own)| with.layers.len() - own.layers.len()).collect()
}

#[test]
fn a_marker_reads_the_impedance_of_a_load() {
    let file = Kept::new("load.s1p", LOAD);
    for kind in [ChartKind::Smith, ChartKind::SParameters] {
        let mut spec = file.spec(kind);
        spec.settings.network.markers = vec![1e9, 9e9];
        let figure = chart_of_file(&spec).expect("a chart");
        let read = &figure.read;
        assert_eq!((&read["file"], &read["ports"], &read["frequencies"]), (&json!("load.s1p"), &json!(1), &json!(3)));
        assert_eq!(read["markers"].as_array().map(Vec::len), Some(1), "one lies outside: {read}");
        assert_eq!(read["markers"][0]["curve"], "S11");
        assert!(is_near(number(read, "/markers/0/impedance_ohm/0"), 30.0, 1e-9), "{read}");
        assert!(is_near(number(read, "/markers/0/impedance_ohm/1"), 40.0, 1e-9), "{read}");
        assert!(is_near(number(read, "/markers/0/swr"), 3.0, 1e-9), "{read}");
        assert!(
            figure.chart.notes.iter().any(|note| note.starts_with("Outside of the file")),
            "{:?}",
            figure.chart.notes
        );
    }
}

#[test]
fn the_circles_of_a_network_are_where_they_are_worked_out_to_be() {
    let file = Kept::new("amplifier.s2p", AMPLIFIER);
    let mut spec = file.spec(ChartKind::Smith);
    spec.settings.network.circles = vec![Circle::Swr(2.0), Circle::Stability, Circle::Gain(20.0), Circle::Noise(1.0)];
    spec.settings.network.at = Some(1.2e9);
    let figure = chart_of_file(&spec).expect("a chart");
    let read = &figure.read;
    assert_eq!(number(read, "/network/at_hz"), 1e9, "the nearest one of the file");
    assert!(is_near(number(read, "/network/k"), 2.6, 1e-9), "{read}");
    assert_eq!(read["network"]["is_stable"], true);
    // 20·(2.6 − √(2.6² − 1)) = 4
    assert!(is_near(number(read, "/network/max_gain_db"), 6.0206, 1e-4), "{read}");
    assert!(is_near(number(read, "/circles/0/radius"), 1.0 / 3.0, 1e-9), "{read}");
    // 0.2 over the square of 0.2
    assert!(is_near(number(read, "/circles/1/radius"), 5.0, 1e-9), "{read}");
    assert!(read["circles"][2]["why_none"].is_string(), "the gain is above the highest: {read}");
    assert!(read["circles"][3]["why_none"].is_string(), "the file has no noise: {read}");

    // the circles of noise and gain need two ports
    let load = Kept::new("load.s1p", LOAD);
    let mut spec = load.spec(ChartKind::Smith);
    spec.settings.network.circles = vec![Circle::Gain(1.0)];
    let figure = chart_of_file(&spec).expect("a chart");
    assert!(
        figure.chart.notes.iter().any(|note| note.contains("need a network of 2 ports")),
        "{:?}",
        figure.chart.notes
    );
}

#[test]
fn a_frequency_pointed_at_is_marked_in_every_pane() {
    let file = Kept::new("load.s1p", LOAD);
    let mut spec = file.spec(ChartKind::SParameters);
    spec.settings.network.views = vec![NetworkView::Magnitude, NetworkView::Smith];
    let figure = chart_of_file(&spec).expect("a chart");
    assert!(matches!(figure.chart.panes[1].plane, Plane::Smith(_)));
    assert_eq!((figure.row_of([0, 0], 1), figure.row_of([1, 0], 1)), (Some(1), Some(1)), "2 GHz");
    assert_eq!(figure.row_of([0, 9], 1), None);
    // a ring in both, and on the Smith chart the circles of its wave ratio, resistance and reactance
    assert_eq!(added(&figure, 1), [1, 4]);
    let marked = figure.marked_with(&[], Some(1));
    let names: Vec<&str> = marked.chart.panes[1].layers.iter().map(|layer| layer.name.as_str()).collect();
    assert!(names.iter().any(|name| name.starts_with("R 150")) && names.contains(&"SWR 3"), "{names:?}");
    assert_eq!(added(&figure, 99), [0, 0], "a place of another file");
}

#[test]
fn a_phase_that_passes_half_a_turn_leads_to_its_own_frequency() {
    let file = Kept::new("line.s1p", "# GHz S MA R 50\n1 0.9 -170\n2 0.9 170\n3 0.9 150\n");
    let figure = chart_of_file(&file.spec(ChartKind::SParameters)).expect("a chart");
    let ve_chart::Mark::Line(phase) = &figure.chart.panes[1].layers[0].mark else {
        panic!("a line")
    };
    assert!(phase.len() > 3, "it breaks at half a turn");
    let last = phase.len() - 1;
    assert_eq!(figure.row_of([1, 0], last), Some(2));
    assert_eq!(added(&figure, 2), [1, 1]);
}

#[test]
fn a_file_that_makes_no_chart_says_why() {
    let amplifier = Kept::new("amplifier.s2p", AMPLIFIER);
    let mut spec = amplifier.spec(ChartKind::Smith);
    spec.settings.network.parameters = vec![[2, 1]];
    assert!(matches!(refused(&spec), NetworkProblem::NoReflection { ports: [2, 1] }));
    spec.settings.network.parameters = vec![[3, 3]];
    assert!(matches!(refused(&spec), NetworkProblem::NoParameter { ports: [3, 3], ports_max: 2 }));
    spec.kind = ChartKind::SParameters;
    assert!(matches!(refused(&spec), NetworkProblem::NoParameter { ports: [3, 3], ports_max: 2 }));

    let load = Kept::new("load.s1p", LOAD);
    let mut spec = load.spec(ChartKind::Smith);
    spec.settings.network.end = NetworkEnd::Load;
    assert!(matches!(refused(&spec), NetworkProblem::NoParameter { .. }), "it has no port 2");

    let letter = Kept::new("letter.s1p", "Dear Ann,\n");
    assert!(matches!(refused(&letter.spec(ChartKind::Smith)), NetworkProblem::Touchstone(_)));
    let folder = tempfile::tempdir().expect("a folder");
    let spec = Spec::of_file(ChartKind::Smith, folder.path().to_str().expect("text"));
    assert!(matches!(refused(&spec), NetworkProblem::Unread(ReadError::NoFile)));
}

#[test]
fn a_chart_of_a_file_reads_as_it_was_written_and_no_lane_has_one() {
    let mut smith = Spec::of_file(ChartKind::Smith, "/bench/amplifier.s2p");
    let network = &mut smith.settings.network;
    (network.end, network.at) = (NetworkEnd::Load, Some(2.4e9));
    network.circles = vec![Circle::Swr(2.0), Circle::Stability, Circle::Matching(0.5)];
    (network.parameters, network.markers) = (vec![[2, 2], [10, 10]], vec![1e9]);
    let mut sweep = Spec::of_file(ChartKind::SParameters, "filter.s2p");
    sweep.settings.network.views = vec![NetworkView::Delay];
    for spec in [&smith, &sweep, &Spec::of_file(ChartKind::Smith, "a.s1p")] {
        assert_eq!(&Spec::read(&spec.json().to_string()).expect("a description"), spec);
    }

    let made = Made::new(&sw_can::frame_track(&[]));
    let offers = offers_of(made.captures.store(), made.track());
    assert!(offers.iter().filter(|offer| offer.kind.is_of_file()).all(|offer| offer.off.is_some()), "{offers:?}");

    let wrong = |field: &str, value: serde_json::Value| {
        let mut json = smith.json();
        *json.pointer_mut(field).expect("a field") = value;
        Spec::read(&json.to_string()).expect_err("refused").field
    };
    assert_eq!(wrong("/input/parameters", json!(["S2"])), "input.parameters");
    assert_eq!(wrong("/input/markers", json!([-1.0])), "input.markers");
    assert_eq!(wrong("/input/circles", json!([{ "of": "stability", "value": 1.0 }])), "input.circles[0].value");
    assert_eq!(wrong("/input/circles", json!([{ "of": "swr" }])), "input.circles[0].value");
    assert_eq!(wrong("/input/touchstone", json!({})), "input.touchstone.file");
    let mut json = smith.json();
    json["tracks"] = json!({ "from": [] });
    assert_eq!(Spec::read(&json.to_string()).expect_err("refused").field, "tracks");
    json = json!({ "chart": 1, "kind": "smith" });
    assert_eq!(Spec::read(&json.to_string()).expect_err("refused").field, "input.touchstone");
}
