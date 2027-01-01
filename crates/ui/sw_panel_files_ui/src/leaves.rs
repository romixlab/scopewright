//! The parts that show one value or set one, each the widget of the device panels for its kind.

use crate::ask::Ask;
use crate::draw::{Drawing, Room};
use crate::entries::Source;
use crate::parts::{Bound, Part, item_of};
use egui::Ui;
use sw_device_panels::DevicePanel;
use sw_panel_files::bind::binding;
use sw_panel_files::fit::Fit;
use sw_panel_files::{KindOwned, NodeOwned, number};
use sw_panels::Failed;
use sw_tree::Items;
use ve_device::{Choice, Kind, LimitBar, Live, NAME_WIDTH, Number, PanelButton, TextEntry, Value, WordSwitch, row, row_with, sign};
use ve_theme::UiExt as _;
use ve_theme::props::hint;
use ww_self::{Effects, ValueOwned};

/// The width of a bar and of a field.
const BAR: f32 = 160.0;
const FIELD: f32 = 96.0;
/// The room of a switch.
const SWITCH: f32 = 72.0;

/// The room of a part's name in its place on a grid: this share of the width at most.
const CELL_NAME: f32 = 0.4;

/// A node and what it shows.
type Shown<'a> = (&'a NodeOwned, &'a Part);

impl<'a> Drawing<'a> {
    /// The node with its name. Why one can never be used stands beside it.
    pub(crate) fn leaf(&mut self, ui: &mut Ui, (node, part): Shown<'_>, room: Room) {
        // a button has its name on it
        if matches!(node.kind, KindOwned::Button { .. }) {
            self.named_button(ui, (node, part));
        } else if room == Room::Column {
            row(ui, &node.label, |ui| self.widget(ui, (node, part), room));
        } else if room == Room::Row {
            ui.horizontal(|ui| {
                ui.muted_label(node.label.as_str());
                self.widget(ui, (node, part), room);
            });
        } else {
            let name = (ui.available_width() * CELL_NAME).min(NAME_WIDTH);
            row_with(ui, &node.label, name, |ui| self.widget(ui, (node, part), room));
        }
        if let Some(why) = part.never() {
            hint(ui, format!("{}: {why}", node.label));
        }
    }

    fn widget(&mut self, ui: &mut Ui, (node, part): Shown<'_>, room: Room) {
        match &node.kind {
            KindOwned::Chart { .. } => self.chart(ui, (node, part), room),
            KindOwned::Table { .. } => self.table(ui, node, part),
            KindOwned::Progress { .. } => self.progress(ui, (node, part)),
            KindOwned::Field { .. } => self.field(ui, (node, part)),
            KindOwned::Slider { .. } => self.slider(ui, (node, part)),
            KindOwned::Switch { .. } => self.switch(ui, (node, part)),
            KindOwned::Choice { .. } => self.choice(ui, (node, part)),
            _ => {
                let number = Number::text(part.text.clone(), part.symbol.as_str());
                ui.add(Value::new(&node.label, &part.about, number).state(self.view.state(node, part)));
            }
        }
    }

    /// How far a value is between the ends of its bar.
    fn progress(&mut self, ui: &mut Ui, (node, part): Shown<'_>) {
        let limits = part.limits();
        let scale = limits.low.unwrap_or(0.0)..=limits.high.unwrap_or(1.0);
        let state = self.view.state(node, part);
        let live = Live { now: part.number, ..Live::default() };
        let bar = LimitBar::new(&node.label, &part.about, Kind::Level, scale).live(live).without_limit();
        drop(bar.written(written(part)).width(BAR).state(state.clone()).show(ui));
        ui.push_id("value", |ui| {
            let number = Number::text(part.text.clone(), part.symbol.as_str());
            ui.add(Value::new(&node.label, &part.about, number).state(state))
        });
    }

    /// A number or a text that is typed.
    fn field(&mut self, ui: &mut Ui, (node, part): Shown<'_>) {
        let state = self.view.state(node, part);
        let current = part.text.as_deref().unwrap_or_default();
        let asked = TextEntry::new(&node.label, &part.about, current).width(FIELD).state(state).show(ui);
        ui.muted_label(part.symbol.as_str());
        if let Some(text) = asked.wanted.filter(|text| text.trim() != current) {
            self.ask_text((node, part), text.trim());
        }
    }

    /// A number that is dragged. Without both ends there is no scale to drag on, so it is typed.
    fn slider(&mut self, ui: &mut Ui, (node, part): Shown<'_>) {
        let limits = part.limits();
        let Some(high) = limits.high.filter(|high| *high > limits.low.unwrap_or(0.0)) else {
            return self.field(ui, (node, part));
        };
        let low = limits.low.unwrap_or(0.0);
        let state = self.view.state(node, part);
        let bar = LimitBar::new(&node.label, &part.about, Kind::Level, low..=high).limit(part.number);
        let asked = bar.written(written(part)).width(BAR).state(state).show(ui);
        let text = asked.held.map(|held| text_at(held, low, part)).or_else(|| part.text.clone());
        ui.label(format!("{} {}", text.unwrap_or_default(), part.symbol));
        if let Some(wanted) = asked.wanted {
            self.ask_text((node, part), &text_at(wanted, low, part));
        }
    }

    fn switch(&mut self, ui: &mut Ui, (node, part): Shown<'_>) {
        let state = self.view.state(node, part);
        let switch = WordSwitch::new(&node.label, &part.about, part.is_on).words("on", "off").width(SWITCH);
        let Some(on) = switch.state(state).show(ui).wanted else { return };
        match &part.bound {
            Bound::Setting(key, _) => self.asks.push(Ask::Setting { key: *key, text: on.to_string() }),
            _ => self.ask_value(node, ValueOwned::Bool(on), if on { "on" } else { "off" }.to_owned()),
        }
    }

    fn choice(&mut self, ui: &mut Ui, (node, part): Shown<'_>) {
        let state = self.view.state(node, part);
        let choice = Choice::new(&node.label, &part.about, part.picked);
        match &part.bound {
            Bound::Item(fit) => {
                let choice = fit.offers.iter().fold(choice, |choice, offer| choice.item(&offer.label, &offer.docs));
                if let Some(offer) = choice.state(state).show(ui).wanted.and_then(|at| fit.offers.get(at)) {
                    self.ask_value(node, offer.value.clone(), offer.label.clone());
                }
            }
            Bound::Setting(key, texts) => {
                let KindOwned::Choice { options, .. } = &node.kind else { return };
                let label = |at: usize| options.get(at).map(|option| option.label.as_str()).filter(|label| !label.is_empty());
                let items = texts.iter().enumerate().map(|(at, text)| label(at).unwrap_or(text));
                let choice = items.fold(choice, |choice, label| choice.item(label, ""));
                if let Some(text) = choice.state(state).show(ui).wanted.and_then(|at| texts.get(at)) {
                    self.asks.push(Ask::Setting { key: *key, text: text.clone() });
                }
            }
            _ => drop(ui.add(Value::new(&node.label, &part.about, Number::text(None::<String>, "")).state(state))),
        }
    }

    fn named_button(&mut self, ui: &mut Ui, (node, part): Shown<'_>) {
        let button = PanelButton::new(&node.label, &part.about).state(self.view.state(node, part));
        let is_reset = matches!(&part.bound, Bound::Item(fit) if fit.effects.contains(Effects::RESET));
        let button = if is_reset { button.sign(sign::RESET) } else { button };
        if ui.add(button).clicked()
            && let Some(Source::Item { device, path }) = self.source(node)
        {
            self.asks.push(Ask::Call { device: *device, path: path.clone() });
        }
    }

    /// What `node` is bound to.
    fn source(&self, node: &NodeOwned) -> Option<&'a Source> {
        let view = self.view;
        let entry = view.sources().entries.of_index(binding(&node.kind)?)?;
        Some(&entry.source)
    }

    /// Asks for the value that the person typed or dragged to, where the panel and the item take it.
    fn ask_text(&mut self, (node, part): Shown<'_>, text: &str) {
        let fit = match &part.bound {
            Bound::Setting(key, _) => return self.asks.push(Ask::Setting { key: *key, text: text.to_owned() }),
            Bound::Item(fit) => fit,
            _ => return,
        };
        let model = item_of(node, self.view.sources()).and_then(|(seat, _)| seat.model.as_deref());
        let Some(model) = model else { return };
        let Some(ty) = &fit.ty else { return };
        let taken = number::typed(text, ty, model).and_then(|value| {
            let number = number::number(&value, ty, model);
            let refused = number.and_then(|number| fit.limits.refusal(number, &part.symbol));
            match refused {
                Some(why) => Err(why),
                None => Ok((said(number, fit, text), value)),
            }
        });
        match (taken, self.source(node)) {
            (Ok((said, value)), _) => self.ask_value(node, value, said),
            (Err(why), Some(Source::Item { device, path })) => {
                let refuse = Ask::Refuse { device: *device, path: path.clone(), why };
                self.asks.push(refuse);
            }
            (Err(_), _) => {}
        }
    }

    fn ask_value(&mut self, node: &NodeOwned, value: ValueOwned, said: String) {
        if let Some(Source::Item { device, path }) = self.source(node) {
            let set = Ask::Set { device: *device, path: path.clone(), value, said };
            self.asks.push(set);
        }
    }
}

/// What a value is that was asked for: its number with its unit, else the `text` typed.
fn said(number: Option<f64>, fit: &Fit, text: &str) -> String {
    number.map_or_else(
        || text.to_owned(),
        |number| format!("{} {}", number::shown(number, None, fit.decimals), fit.symbol()).trim_end().to_owned(),
    )
}

/// How a bar writes a value of `part`.
fn written(part: &Part) -> impl Fn(f64) -> Number + '_ {
    |value| Number::text(Some(shown(value, part)), part.symbol.as_str())
}

/// `number` with as many decimals as the item of `part` has.
fn shown(number: f64, part: &Part) -> String {
    let decimals = match &part.bound {
        Bound::Item(fit) => fit.decimals,
        _ => None,
    };
    number::shown(number, None, decimals)
}

/// The text of the value that a mark dragged to `at` means: on the next step of the panel, counted from `low`.
fn text_at(at: f64, low: f64, part: &Part) -> String {
    let step = part.limits().step.filter(|step| *step > 0.0);
    let number = step.map_or(at, |step| low + ((at - low) / step).round() * step);
    shown(number, part)
}

/// Sends `ask` to its device, by the command of every device panel: the gate decides, and the panel's foot asks before
/// a dangerous call.
pub(crate) fn send(device: &mut DevicePanel<Items>, ask: Ask) {
    match ask {
        Ask::Set { path, value, said, .. } => device.send(path.clone(), |device| async move {
            device.write_value(&path, &value).await?;
            Ok::<_, Failed>(format!("{path} is set to {said}."))
        }),
        Ask::Call { path, .. } => device.send(path.clone(), |device| async move {
            let answer = device.call_named(&path).await?;
            Ok::<_, Failed>(format!("{path}: {answer}."))
        }),
        Ask::Refuse { path, why, .. } => device.refuse(path, &why),
        Ask::Setting { .. } | Ask::Page { .. } | Ask::Role { .. } | Ask::Allow => {}
    }
}
