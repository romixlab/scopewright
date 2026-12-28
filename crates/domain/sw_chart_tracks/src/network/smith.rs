//! The Smith chart of a network: the reflections of its ports and the circles at one frequency.

use super::{Opened, hertz, reflection};
use crate::figure::Figure;
use crate::settings::parameter_name;
use crate::{Circle, NetworkProblem, NetworkSettings, NoChart};
use serde_json::{Value, json};
use ve_chart::Unit;
use ve_chart_kinds::radio::twoport::{MaxGain, TwoPort};
use ve_chart_kinds::radio::{AskReading, SmithChart, SmithReading, Trace};

/// The Smith chart of `opened`.
pub(super) fn draw(opened: &Opened, settings: &NetworkSettings) -> Result<Figure, NoChart> {
    let network = &opened.network;
    let asked = if settings.parameters.is_empty() {
        vec![[settings.end.port(); 2]]
    } else {
        settings.parameters.clone()
    };
    let reference = reference(opened, &asked)?;
    let mut chart = SmithChart::new(reference).end(settings.end.end());
    let mut names = Vec::new();
    for [to, from] in &asked {
        let gamma = network.curve(*to, *from).unwrap_or_default();
        let name = network.name(*to, *from).unwrap_or_else(|| parameter_name([*to, *from]));
        chart = chart.trace(Trace::new(name.as_str(), network.frequency().to_vec(), gamma));
        names.push(name);
    }
    let mut notes = vec![format!(
        "The middle is {}, the reference of the file.",
        Unit::new("Ω").text(reference)
    )];
    let mut two_port = Value::Null;
    if settings.circles.iter().any(|circle| circle.needs_network()) {
        let (at, network_at) = at(opened, settings.at);
        if let Some(found) = network_at {
            two_port = two_port_json(at, &found);
            notes.push(format!("The circles are those at {}.", hertz(at)));
            let ends = if found.is_stable() {
                "no passive end makes it swing"
            } else {
                "some passive ends make it swing"
            };
            notes.push(format!("There K is {}: {ends}.", Unit::none().text(found.k())));
            chart = chart.network(found, network.noise_at(at));
        } else {
            let ports = network.ports();
            notes.push(format!(
                "Circles of noise, gain, matching and stability need a network of 2 ports; this one has {ports}."
            ));
        }
    }
    chart.circles = settings.circles.iter().map(|circle| circle.ask()).collect();
    chart.markers.clone_from(&settings.markers);
    notes.extend(opened.marker_notes(&settings.markers));
    let (picture, got) = chart.draw().map_err(NetworkProblem::Smith)?;
    let read = json!({
        "reference_ohm": reference,
        "network": two_port,
        "circles": settings.circles.iter().zip(&got.circles).map(|(circle, got)| circle_json(*circle, got)).collect::<Vec<_>>(),
        "markers": markers(&chart, &names, &got),
    });
    Ok(opened.figure(picture, (&names, read), notes))
}

/// The one reference resistance of the ports whose reflections are `asked` for, in ohms.
fn reference(opened: &Opened, asked: &[[usize; 2]]) -> Result<f64, NetworkProblem> {
    let mut found = None;
    for ports @ [to, from] in asked.iter().copied() {
        let ports_max = opened.network.ports();
        let (Some(own), Some(_)) = (opened.network.reference(to), opened.network.reference(from)) else {
            return Err(NetworkProblem::NoParameter { ports, ports_max });
        };
        if to != from {
            return Err(NetworkProblem::NoReflection { ports });
        }
        if found.is_some_and(|other| other != own) {
            return Err(NetworkProblem::References);
        }
        found = Some(own);
    }
    found.ok_or(NetworkProblem::References)
}

/// The frequency of the file nearest to `asked`, else its middle one, and the network there.
fn at(opened: &Opened, asked: Option<f64>) -> (f64, Option<TwoPort>) {
    let frequency = opened.network.frequency();
    let nearest = asked.and_then(|asked| {
        let rows = frequency.iter().enumerate();
        rows.min_by(|a, b| (a.1 - asked).abs().total_cmp(&(b.1 - asked).abs())).map(|(row, _)| row)
    });
    let row = nearest.unwrap_or(frequency.len() / 2);
    (frequency.get(row).copied().unwrap_or(0.0), opened.network.two_port(row))
}

/// What a network of two ports can do at the frequency `at`.
fn two_port_json(at: f64, network: &TwoPort) -> Value {
    let (gain, is_matched) = match network.max_gain() {
        Some(MaxGain::Available(gain)) => (Some(gain), true),
        Some(MaxGain::Stable(gain)) => (Some(gain), false),
        None => (None, false),
    };
    json!({
        "at_hz": at,
        "k": network.k(),
        "mu": network.mu(),
        "is_stable": network.is_stable(),
        // that of both ends matched, or at the edge of stability
        "max_gain_db": gain.map(|gain| 10.0 * libm::log10(gain)),
        "max_gain_is_matched": is_matched,
    })
}

fn circle_json(circle: Circle, got: &AskReading) -> Value {
    let mut told = circle.json();
    match &got.circle {
        Ok(found) => {
            told["center"] = json!([found.center.re, found.center.im]);
            told["radius"] = found.radius.into();
        }
        Err(why) => told["why_none"] = why.to_string().into(),
    }
    told
}

fn markers(chart: &SmithChart, names: &[String], got: &SmithReading) -> Vec<Value> {
    let rows = chart.markers.iter().zip(&got.markers);
    let read = rows.flat_map(|(at, row)| {
        names.iter().zip(row).filter_map(move |(name, mark)| {
            let mut told = reflection(mark.as_ref()?);
            told["curve"] = name.as_str().into();
            told["at_hz"] = (*at).into();
            Some(told)
        })
    });
    read.collect()
}
