//! Pages taken apart into tags and texts, for the checks. The pages are written here, so a tag that is left open is an
//! error, not something to guess about.

/// A tag that opens an element.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tag<'a> {
    pub(crate) name: &'a str,
    /// Names and values as written; an attribute without a value has an empty one.
    pub(crate) attributes: Vec<(&'a str, &'a str)>,
    /// It holds nothing and has no end tag.
    pub(crate) is_alone: bool,
}

impl<'a> Tag<'a> {
    /// The value of the attribute `name`.
    pub(crate) fn get(&self, name: &str) -> Option<&'a str> {
        self.attributes.iter().find(|(key, _)| *key == name).map(|(_, value)| *value)
    }
}

/// A part of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Piece<'a> {
    Open(Tag<'a>),
    Close(&'a str),
    /// A text between two tags, never empty.
    Text(&'a str),
}

/// The elements that hold nothing.
const ALONE: [&str; 9] = ["area", "base", "br", "hr", "img", "input", "link", "meta", "source"];

/// The elements whose text holds no tags.
const RAW: [&str; 2] = ["script", "style"];

/// The parts of `html`, in order.
///
/// # Errors
///
/// What is not closed.
pub(crate) fn pieces(html: &str) -> Result<Vec<Piece<'_>>, String> {
    let mut pieces = Vec::new();
    let mut rest = html;
    while !rest.is_empty() {
        let (text, tags) = rest.split_at(rest.find('<').unwrap_or(rest.len()));
        if !text.is_empty() {
            pieces.push(Piece::Text(text));
        }
        rest = tags;
        if let Some(comment) = rest.strip_prefix("<!--") {
            rest = comment.split_once("-->").ok_or("a comment is not closed")?.1;
        } else if let Some(tag) = rest.strip_prefix('<') {
            rest = one_tag(tag, &mut pieces)?;
        }
    }
    Ok(pieces)
}

/// Reads the tag whose `<` stood before `text`; what follows it.
fn one_tag<'a>(text: &'a str, pieces: &mut Vec<Piece<'a>>) -> Result<&'a str, String> {
    let end = tag_end(text).ok_or_else(|| format!("the tag <{} is not closed", text.chars().take(20).collect::<String>()))?;
    let (inside, rest) = (&text[..end], &text[end + 1..]);
    if inside.starts_with('!') {
        return Ok(rest);
    }
    if let Some(name) = inside.strip_prefix('/') {
        pieces.push(Piece::Close(name.trim()));
        return Ok(rest);
    }
    let (inside, is_closed) = inside.strip_suffix('/').map_or((inside, false), |inside| (inside, true));
    let (name, attributes) = inside.split_at(inside.find(char::is_whitespace).unwrap_or(inside.len()));
    let is_alone = is_closed || ALONE.contains(&name);
    pieces.push(Piece::Open(Tag { name, attributes: attributes_of(attributes)?, is_alone }));
    if is_alone || !RAW.contains(&name) {
        return Ok(rest);
    }
    let close = rest.find(&format!("</{name}>")).ok_or_else(|| format!("<{name}> is not closed"))?;
    let (raw, rest) = rest.split_at(close);
    if !raw.is_empty() {
        pieces.push(Piece::Text(raw));
    }
    Ok(rest)
}

/// Where the `>` of a tag is: not one inside quotes.
fn tag_end(text: &str) -> Option<usize> {
    let mut is_quoted = false;
    text.char_indices().find_map(|(at, c)| {
        is_quoted ^= c == '"';
        (c == '>' && !is_quoted).then_some(at)
    })
}

/// The attributes of a tag: `name`, or `name="value"` with double quotes.
pub(crate) fn attributes_of(text: &str) -> Result<Vec<(&str, &str)>, String> {
    let mut found = Vec::new();
    let mut rest = text.trim();
    while !rest.is_empty() {
        let (name, after) = rest.split_at(rest.find(|c: char| c == '=' || c.is_whitespace()).unwrap_or(rest.len()));
        let value = match after.strip_prefix('=') {
            Some(after) => {
                let quoted = after.strip_prefix('"').and_then(|after| after.split_once('"'));
                let (value, after) = quoted.ok_or_else(|| format!("the value of {name} is not in double quotes"))?;
                rest = after;
                value
            }
            None => {
                rest = after;
                ""
            }
        };
        found.push((name, value));
        rest = rest.trim_start();
    }
    Ok(found)
}

/// `text` as it stands in a page or in a value of an attribute.
pub(crate) fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_comes_apart_into_tags_and_texts() {
        let found = pieces("<!doctype html><!-- <b> --><p class=\"a > b\" hidden>Hi<br>you</p>").expect("a page");
        let tag = |name, attributes: &[(&'static str, &'static str)], is_alone| {
            Piece::Open(Tag { name, attributes: attributes.to_vec(), is_alone })
        };
        let wanted = [
            tag("p", &[("class", "a > b"), ("hidden", "")], false),
            Piece::Text("Hi"),
            tag("br", &[], true),
            Piece::Text("you"),
            Piece::Close("p"),
        ];
        assert_eq!(found, wanted);
    }

    #[test]
    fn a_script_holds_no_tags() {
        let found = pieces("<script>if (a<b) c()</script>").expect("a page");
        assert_eq!(found.get(1), Some(&Piece::Text("if (a<b) c()")));
        assert_eq!(found.len(), 3);
    }

    #[test]
    fn what_is_left_open_is_an_error() {
        for bad in ["<p class=\"a>", "<!-- x", "<a href='/x'>", "<script>1"] {
            assert!(pieces(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_text_stays_a_text() {
        assert_eq!(escape("a<b> & \"c\""), "a&lt;b&gt; &amp; &quot;c&quot;");
    }
}
