//! S-parameters over frequency.

use super::{Opened, reflection};
use crate::figure::Figure;
use crate::{NetworkProblem, NetworkSettings, NoChart};
use serde_json::{Value, json};
use ve_chart_kinds::radio::{SweepChart, SweepReading};

/// The most parameters that are drawn unasked.
const USUAL_MAX: usize = 9;

/// The chart of the S-parameters of `opened`.
pub(super) fn draw(opened: &Opened, settings: &NetworkSettings) -> Result<Figure, NoChart> {
    let network = &opened.network;
    let ports_max = network.ports();
    let every = || (1..=ports_max).flat_map(move |to| (1..=ports_max).map(move |from| [to, from]));
    let mut notes = Vec::new();
    let asked = if settings.parameters.is_empty() {
        if ports_max * ports_max > USUAL_MAX {
            notes.push(format!("The first {USUAL_MAX} of {} parameters: choose others in Settings.", ports_max * ports_max));
        }
        every().take(USUAL_MAX).collect()
    } else {
        settings.parameters.clone()
    };
    let is_there = |ports: &[usize; 2]| ports.iter().all(|port| (1..=ports_max).contains(port));
    if let Some(ports) = asked.iter().copied().find(|ports| !is_there(ports)) {
        return Err(NetworkProblem::NoParameter { ports, ports_max }.into());
    }
    let last = [ports_max; 2];
    let mut chart = SweepChart::of(network, &asked).ok_or(NetworkProblem::NoParameter { ports: last, ports_max })?;
    chart.views = settings.views.iter().map(|view| view.view()).collect();
    chart.markers.clone_from(&settings.markers);
    notes.extend(opened.marker_notes(&settings.markers));
    let (picture, got) = chart.draw().map_err(NetworkProblem::Sweep)?;
    let names: Vec<String> = chart.curves.iter().map(|curve| curve.name.clone()).collect();
    let read = json!({ "curves": curves(&names, &got), "markers": markers(&chart, &got) });
    Ok(opened.figure(picture, (&names, read), notes))
}

fn curves(names: &[String], got: &SweepReading) -> Vec<Value> {
    let end = |at: Option<[f64; 2]>| at.map(|[at, level]| json!({ "at_hz": at, "level_db": level }));
    let read = names.iter().zip(&got.curves).map(|(name, curve)| {
        json!({
            "name": name,
            "lowest": end(curve.lowest),
            "highest": end(curve.highest),
            "frequencies_without_delay": curve.delays_missing,
        })
    });
    read.collect()
}

fn markers(chart: &SweepChart, got: &SweepReading) -> Vec<Value> {
    let rows = chart.markers.iter().zip(&got.markers);
    let read = rows.flat_map(|(at, row)| {
        chart.curves.iter().zip(row).filter_map(move |(curve, mark)| {
            let mark = mark.as_ref()?;
            let mut told = mark.reflection.as_ref().map_or_else(|| json!({}), reflection);
            told["curve"] = curve.name.as_str().into();
            told["at_hz"] = (*at).into();
            told["level_db"] = mark.level.into();
            told["phase_deg"] = mark.degrees.into();
            // a step of the phase too wide for a delay leaves none
            told["delay_s"] = mark.delay.ok().into();
            Some(told)
        })
    });
    read.collect()
}
