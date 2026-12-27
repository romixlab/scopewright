//! The microphone of a film that is about to begin. It is off at first, and only [Microphone::switch] opens a card.
//!
//! The card is closed when the switch goes off, when another card is picked, and with the drop of the [Microphone].

use egui::Ui;
use std::sync::Arc;
use std::time::Duration;
use sw_commands::Commands;
use sw_devices::VoiceSource;
use sw_record_ui::{card_choice, level_bar};
use sw_video::Voice;
use ve_basics::calls::im_promise::{Promise, Runtime};
use ve_theme::{Tone, UiExt as _};
use ww_si::Percent;

/// What the work on the sound cards is called where it runs.
const TASK: &str = "video-microphone";

/// How often the level is drawn anew.
const LEVEL_EVERY: Duration = Duration::from_millis(50);

/// Where the cards are, and what runs the work on them: listing and opening one may block.
pub struct Ears<'a> {
    /// Runs the blocking work off the window's thread.
    pub commands: &'a Commands,
    /// Runs the calls.
    pub calls: &'a Runtime,
    /// The cards; `None` where the app has none to offer.
    pub voices: Option<Arc<dyn VoiceSource>>,
}

/// The card the person films with.
pub struct Chosen {
    /// Its key.
    pub card: String,
    /// The card, open since the person switched it on, so that nothing is lost while the film opens it too; `None` while it
    /// was still opening. Its drop lets the card go.
    pub voice: Option<Voice>,
}

/// The card that is open or opening.
struct Opened {
    key: String,
    coming: Option<Promise<Voice, String>>,
    voice: Option<Voice>,
    level: Percent<u8>,
    why_not: Option<String>,
}

/// The cards, by key and name.
type Cards = Vec<(String, String)>;

/// The microphone's switch, with the choice of the card and its level while it is on.
#[derive(Default)]
pub struct Microphone {
    is_on: bool,
    listing: Option<Promise<Cards, String>>,
    cards: Cards,
    /// Why there is no list of the cards.
    why_none: Option<String>,
    picked: Option<String>,
    opened: Option<Opened>,
}

impl Microphone {
    /// Switched off, `last` being the card chosen last. No card is opened and none is looked for.
    pub fn new(last: Option<String>) -> Self {
        Self { picked: last, ..Self::default() }
    }

    /// Whether the person switched it on.
    pub fn is_on(&self) -> bool {
        self.is_on
    }

    /// The key of the card picked.
    pub fn picked(&self) -> Option<&str> {
        self.picked.as_deref()
    }

    /// Switches it on, which lists the cards and opens the one picked, or off, which closes it.
    pub fn switch(&mut self, ears: &Ears<'_>, is_on: bool) {
        self.is_on = is_on;
        self.opened = None;
        self.listing = None;
        self.why_none = None;
        if !is_on {
            return;
        }
        let Some(voices) = ears.voices.clone() else {
            self.why_none = Some("This app has no sound cards to listen to".to_owned());
            return;
        };
        let commands = ears.commands.clone();
        self.listing = Some(Promise::spawn(ears.calls, "video.microphones", async move {
            let list = move || voices.cards().into_iter().map(|card| (card.key, card.name)).collect();
            commands.blocking(TASK, list).await.map_err(|why| why.to_string())
        }));
    }

    /// Takes in the list, opens the card picked and measures it.
    fn follow(&mut self, ears: &Ears<'_>) {
        match self.listing.as_mut().and_then(Promise::take) {
            Some(Ok(cards)) => {
                self.listing = None;
                self.cards = cards;
                let is_there = |key: &String| self.cards.iter().any(|(card, _)| card == key);
                if !self.picked.as_ref().is_some_and(is_there) {
                    self.picked = self.cards.first().map(|(key, _)| key.clone());
                }
            }
            Some(Err(why)) => {
                self.listing = None;
                self.why_none = Some(why.to_string());
            }
            None => {}
        }
        if !self.is_on || self.listing.is_some() || self.why_none.is_some() {
            return;
        }
        if self.opened.as_ref().map(|opened| &opened.key) != self.picked.as_ref() {
            // the one before closes first
            self.opened = None;
            self.opened = self.picked.clone().map(|key| Opened::new(ears, key));
        }
        if let Some(opened) = &mut self.opened {
            opened.follow();
        }
    }

    /// Draws the choice of the card and its level while it is on. Called in each frame it may be heard in.
    pub fn show(&mut self, ui: &mut Ui, ears: &Ears<'_>) {
        self.follow(ears);
        if !self.is_on {
            return;
        }
        ui.ctx().request_repaint_after(LEVEL_EVERY);
        if self.listing.is_some() {
            ui.muted_label("Looking for the sound cards");
            return;
        }
        card_choice(ui, &self.cards, &mut self.picked);
        let name = self.cards.iter().find(|(key, _)| Some(key) == self.picked.as_ref()).map(|(_, name)| name.as_str());
        if let (Some(opened), Some(name)) = (&self.opened, name) {
            if opened.voice.as_ref().is_some_and(Voice::is_recorded) {
                ui.muted_label("A recording has this card: its lane shows the level");
            } else {
                level_bar(ui, opened.level, name);
            }
        }
        let why = self.why_none.as_ref().or(self.opened.as_ref().and_then(|opened| opened.why_not.as_ref()));
        if let Some(why) = why {
            let ink = Tone::Crit.ink(&ui.tokens());
            ui.colored_label(ink, format!("Not heard: {why}"));
        }
    }

    /// The card the film gets, which leaves this switched off; `None` while it is off.
    ///
    /// # Errors
    ///
    /// Why no card is ready though it is on: a film without the voice is not what the person asked for.
    pub fn take(&mut self) -> Result<Option<Chosen>, String> {
        if !self.is_on {
            return Ok(None);
        }
        if let Some(why) = self.why_none.as_ref().or(self.opened.as_ref().and_then(|opened| opened.why_not.as_ref())) {
            return Err(format!("The microphone is not heard: {why}"));
        }
        if self.listing.is_some() {
            return Err("The app still looks for the sound cards".to_owned());
        }
        let Some(card) = self.picked.clone() else {
            return Err("This PC has no sound card to listen to".to_owned());
        };
        self.is_on = false;
        let opened = self.opened.take().filter(|opened| opened.key == card);
        Ok(Some(Chosen { card, voice: opened.and_then(|opened| opened.voice) }))
    }
}

impl Opened {
    /// The card `key`, on its way.
    fn new(ears: &Ears<'_>, key: String) -> Self {
        let coming = ears.voices.clone().map(|voices| {
            let (commands, card) = (ears.commands.clone(), key.clone());
            Promise::spawn(ears.calls, "video.microphone", async move {
                let open = move || Voice::open(&*voices, &card);
                let opened = commands.blocking(TASK, open).await.map_err(|why| why.to_string())?;
                opened.map_err(|why| why.to_string())
            })
        });
        Self { key, coming, voice: None, level: Percent::new(0), why_not: None }
    }

    fn follow(&mut self) {
        match self.coming.as_mut().and_then(Promise::take) {
            Some(Ok(voice)) => {
                self.voice = Some(voice);
                self.coming = None;
            }
            Some(Err(why)) => {
                self.why_not = Some(why.to_string());
                self.coming = None;
            }
            None => {}
        }
        match self.voice.as_mut().map(Voice::level) {
            Some(Ok(level)) => self.level = level,
            Some(Err(why)) => {
                self.voice = None;
                self.level = Percent::new(0);
                self.why_not = Some(why.to_string());
            }
            None => {}
        }
    }
}
