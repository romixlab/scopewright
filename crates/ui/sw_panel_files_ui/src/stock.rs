//! The APIs of the connected devices, each asked for once it is looked at: the panel may not name the device yet.

use crate::entries::Revision;
use crate::seats::Seats;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_panels::Started;
use sw_tree::Reached;
use sw_tree::device::reach;
use ww_self::ApiBundleOwned;

/// The API of a device, or why it is not known.
type Model = Result<Arc<ApiBundleOwned>, String>;

/// The APIs by the roles of their devices.
#[derive(Default)]
pub(crate) struct Stock {
    asked: Started<(String, Model)>,
    known: BTreeMap<String, Known>,
}

struct Known {
    /// The read of the connected devices that it was asked after.
    read: Revision,
    /// What came last; it stays until the next answer.
    model: Option<Model>,
}

impl Stock {
    /// Takes the answers that came; it never blocks.
    pub(crate) fn poll(&mut self, seats: &Seats) {
        for (role, model) in self.asked.poll().into_iter().filter_map(Result::ok) {
            if let Some(known) = self.known.get_mut(&role) {
                known.model = Some(model);
            }
        }
        if let Ok(connected) = seats.connected() {
            self.known.retain(|role, _| connected.iter().any(|device| device.role == *role));
        }
    }

    /// The API of the device under `role`; `None` until the device has told it.
    pub(crate) fn model(&mut self, seats: &Seats, role: &str) -> Option<Model> {
        let read = seats.read();
        let is_asked = self.known.get(role).is_some_and(|known| known.read == read);
        if !is_asked && self.ask(seats, role) {
            let known = self.known.entry(role.to_owned()).or_insert(Known { read, model: None });
            known.read = read;
        }
        self.known.get(role)?.model.clone()
    }

    /// Asks the device; not while as many wait for an answer as may: a later frame asks then.
    fn ask(&mut self, seats: &Seats, role: &str) -> bool {
        let role = role.to_owned();
        let started = self.asked.start(|| {
            sw_panels::spawn(seats.api(), "panel.parts", |caller| async move {
                let model = match reach(caller, role.clone()).await {
                    Ok(Reached::Up { model: Some(tagged), .. }) => Ok(tagged.model),
                    Ok(Reached::Up { model: None, .. }) => Err("The device answers no introspection of its API".to_owned()),
                    Ok(Reached::Absent) => Err(format!("{role} is not connected")),
                    Err(why) => Err(format!("The device cannot be asked: {why}")),
                };
                Ok((role, model))
            })
        });
        started.is_ok()
    }
}
