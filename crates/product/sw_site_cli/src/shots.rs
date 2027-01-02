//! The pictures of the app: `site/pictures/shots.json` tells of each what it shows and from which version it was taken,
//! and `site/places.toml` where the pages show it.

use crate::html::escape;
use crate::units::Px;
use exact_units::Secs;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// What was taken, as the program that takes the pictures writes it. Its other fields are notes for people.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Shots {
    #[serde(default)]
    shots: Vec<Shot>,
    #[serde(default)]
    films: Vec<Film>,
}

/// One picture in one theme, in several widths.
#[derive(Debug, Clone, Deserialize)]
struct Shot {
    stem: String,
    width: Px<u32>,
    height: Px<u32>,
    widths: Vec<Px<u32>>,
    alt: String,
    app: String,
}

#[derive(Debug, Clone, Deserialize)]
struct Film {
    stem: String,
    width: Px<u32>,
    height: Px<u32>,
    seconds: Secs<f64>,
    alt: String,
    app: String,
}

/// Where the pages show pictures, from `site/places.toml`.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Places {
    /// How wide a picture is on the page, by a name, as the attribute `sizes` has it.
    #[serde(default)]
    sizes: BTreeMap<String, String>,
    #[serde(default)]
    place: BTreeMap<String, Place>,
    #[serde(default)]
    film: BTreeMap<String, FilmPlace>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Place {
    /// The picture's name without its theme.
    picture: String,
    sizes: String,
    /// The place shows the cut with `-card` in its name, and a click the whole picture.
    #[serde(default)]
    is_card: bool,
}

/// A film, or a part cut from one, which then has its own files, size, and words.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct FilmPlace {
    film: String,
    #[serde(default)]
    cut: Option<Cut>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Cut {
    stem: String,
    width: Px<u32>,
    height: Px<u32>,
    alt: String,
}

/// A picture narrower than this is shown no larger than [`POINTS_PER_PIXEL`] allows.
const SMALL: Px<u32> = Px::new(1900);

/// A picture that is not wide gets this many points of the page for each of its pixels, so that it is never blown up.
const POINTS_PER_PIXEL: f64 = 0.6;

/// A film may be larger: nobody reads small text in it.
const FILM_POINTS_PER_PIXEL: f64 = 0.75;

/// The width of the picture in WebP, for a browser that knows no AVIF: the first that is this wide.
const FALLBACK: Px<u32> = Px::new(800);

/// A theme of the page, and the class of what is shown in it alone.
const THEMES: [(&str, &str); 2] = [("light", "in-light"), ("dark", "in-dark")];

/// The pictures as the pages show them.
pub(crate) struct Pictures<'a> {
    pub(crate) shots: &'a Shots,
    pub(crate) places: &'a Places,
}

impl Pictures<'_> {
    /// The picture at the place `key` in both themes. A click opens the whole of it.
    pub(crate) fn pair(&self, key: &str) -> Result<String, String> {
        let place = self.place(key)?;
        let mut html = String::new();
        for (theme, class) in THEMES {
            let whole = self.shot(&place.picture, theme)?;
            let card = place.is_card.then(|| self.shot(&format!("{}-card", place.picture), theme)).transpose()?;
            let shown = self.picture(place, card.unwrap_or(whole), theme, "")?;
            let largest = widest(whole)?;
            write!(
                html,
                "<a class=\"large {class}\" href=\"{{{{asset:{stem}-{largest}.avif}}}}\" \
                 data-large=\"{}\" data-of=\"The app, {}\" title=\"See it large\" aria-label=\"See it large: {}\">{shown}</a>",
                whole.width.get(),
                escape(&whole.app),
                escape(&whole.alt),
                stem = whole.stem,
                largest = largest.get(),
            )
            .expect("a string takes every write");
        }
        Ok(html)
    }

    /// The light and the dark picture at the place `key`, one above the other.
    pub(crate) fn both(&self, key: &str) -> Result<String, String> {
        let place = self.place(key)?;
        let one = |theme, class| self.picture(place, self.shot(&place.picture, theme)?, theme, class);
        Ok(one("light", "half-light")? + &one("dark", "half-dark")?)
    }

    /// The version or versions that the picture at `key` was taken from.
    pub(crate) fn version(&self, key: &str) -> Result<String, String> {
        let picture = &self.place(key)?.picture;
        let mut versions = THEMES.iter().map(|(theme, _)| self.shot(picture, theme).map(|shot| shot.app.clone()));
        let (light, dark) = (versions.next().transpose()?.unwrap_or_default(), versions.next().transpose()?.unwrap_or_default());
        Ok(escape(&if light == dark { light } else { format!("{light} and {dark}") }))
    }

    /// The declarations that keep a small picture small.
    pub(crate) fn limit(&self, key: &str) -> Result<Option<String>, String> {
        let place = self.place(key)?;
        let shot = self.shot(&place.picture, "light")?;
        Ok((!place.is_card && shot.width < SMALL).then(|| narrow(shot.width, POINTS_PER_PIXEL)))
    }

    /// The film at the place `key` behind its first picture, its limit, and the version it was taken from. Nothing of
    /// it is loaded before a click; without JavaScript the link opens the file.
    pub(crate) fn film(&self, key: &str) -> Result<(String, Option<String>, String), String> {
        let place = self.places.film.get(key).ok_or_else(|| format!("places.toml has no film {key}"))?;
        let film = self.shots.films.iter().find(|film| film.stem == place.film);
        let film = film.ok_or_else(|| format!("shots.json has no film {}", place.film))?;
        let (stem, width, height, alt) = place.cut.as_ref().map_or_else(
            || (&film.stem, film.width, film.height, &film.alt),
            |cut| (&cut.stem, cut.width, cut.height, &cut.alt),
        );
        let length = film.seconds;
        let html = format!(
            "<a class=\"play\" href=\"{{{{asset:{stem}.mp4}}}}\" data-film=\"{{{{asset:{stem}.webm}}}}\" \
             aria-label=\"Play the film, {length:.0}, no sound: {alt}\" title=\"Play the film. It has no sound\">\
             <picture><source type=\"image/avif\" srcset=\"{{{{asset:{stem}.avif}}}}\">\
             <img src=\"{{{{asset:{stem}.webp}}}}\" alt=\"\" width=\"{}\" height=\"{}\" loading=\"lazy\" decoding=\"async\"></picture>\
             <span class=\"go\" aria-hidden=\"true\">Play, {length:.0}</span></a>",
            width.get(),
            height.get(),
            alt = escape(alt),
        );
        let limit = place.cut.as_ref().map(|cut| narrow(cut.width, FILM_POINTS_PER_PIXEL));
        Ok((html, limit, escape(&film.app)))
    }

    /// One picture: AVIF in every width, and WebP in one. A narrow screen gets the cut with `-phone` in its name, where
    /// there is one, as the text of a whole window is too small there.
    fn picture(&self, place: &Place, shot: &Shot, theme: &str, class: &str) -> Result<String, String> {
        let sizes = self
            .places
            .sizes
            .get(&place.sizes)
            .ok_or_else(|| format!("places.toml has no sizes {}", place.sizes))?;
        let phone = if place.is_card {
            None
        } else {
            self.shot(&format!("{}-phone", place.picture), theme).ok()
        };
        let phone = phone.map_or_else(String::new, |phone| {
            format!(
                "<source media=\"(max-width: 640px)\" type=\"image/avif\" srcset=\"{}\" sizes=\"90vw\" width=\"{}\" height=\"{}\">",
                candidates(phone),
                phone.width.get(),
                phone.height.get()
            )
        });
        let fallback = shot.widths.iter().copied().find(|width| *width >= FALLBACK).map_or_else(|| widest(shot), Ok)?;
        let class = if class.is_empty() {
            String::new()
        } else {
            format!(" class=\"{class}\"")
        };
        Ok(format!(
            "<picture{class}>{phone}<source type=\"image/avif\" srcset=\"{}\" sizes=\"{sizes}\">\
             <img src=\"{{{{asset:{}-{}.webp}}}}\" alt=\"{}\" width=\"{}\" height=\"{}\" loading=\"lazy\" decoding=\"async\"></picture>",
            candidates(shot),
            shot.stem,
            fallback.get(),
            escape(&shot.alt),
            shot.width.get(),
            shot.height.get(),
        ))
    }

    fn place(&self, key: &str) -> Result<&Place, String> {
        self.places.place.get(key).ok_or_else(|| format!("places.toml has no place {key}"))
    }

    fn shot(&self, picture: &str, theme: &str) -> Result<&Shot, String> {
        let stem = format!("{picture}-{theme}");
        let shot = self.shots.shots.iter().find(|shot| shot.stem == stem);
        shot.ok_or_else(|| format!("shots.json has no picture {stem}"))
    }
}

/// The files of `shot` with their widths, as `srcset` has them.
fn candidates(shot: &Shot) -> String {
    let one = |width: &Px<u32>| format!("{{{{asset:{}-{width}.avif}}}} {width}w", shot.stem, width = width.get());
    shot.widths.iter().map(one).collect::<Vec<_>>().join(", ")
}

fn widest(shot: &Shot) -> Result<Px<u32>, String> {
    shot.widths
        .iter()
        .copied()
        .max()
        .ok_or_else(|| format!("the picture {} has no widths in shots.json", shot.stem))
}

/// A frame around a picture of `width`, with the space that the frame itself takes.
fn narrow(width: Px<u32>, points: f64) -> String {
    format!("max-width: calc({:.0}px + 1.5rem)", f64::from(width.get()) * points)
}
