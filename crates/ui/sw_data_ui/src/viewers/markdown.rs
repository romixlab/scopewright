//! A note in Markdown as the blocks it is drawn from (DATA-3).
//!
//! Everything is safe to show here already, but for the addresses of links and pictures, which stay as they stand in
//! the note. HTML is text like any other.

use super::words::{visible, words};
use core::mem;
use pulldown_cmark::{CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::sync::Arc;

/// Most blocks of a note that is drawn: paragraphs, rows of tables, pictures.
const BLOCKS_MAX: usize = 3_000;
/// Most links and pieces of text in a style of their own in a note that is drawn.
const PIECES_MAX: usize = 20_000;
/// Most cells in all tables of a note that is drawn, and in one of them: a table is laid out whole.
const CELLS_MAX: usize = 4_000;
const TABLE_CELLS_MAX: usize = 1_000;
/// Most pieces, and most bytes of text once it is written out, of a paragraph or a table: what is laid out at once.
const BLOCK_PIECES_MAX: usize = 1_500;
const BLOCK_BYTES_MAX: usize = 16 << 10;
/// Most bytes of a whole note once it is written out: a byte that does not show takes up to ten.
const NOTE_WRITTEN_MAX: usize = 1 << 20;
/// The longest address of a link or a picture. A longer one is left out, and the note says so.
const ADDRESS_BYTES_MAX: usize = 2_048;
/// The bytes of code in one block; longer code goes on in the next.
const CODE_BYTES_MAX: usize = 4_096;
/// What a piece or a cell weighs beside the bytes of its text.
const PIECE_WEIGHT: usize = 100;
/// How many bytes of text a line is guessed to hold before it is laid out.
const LINE_BYTES_GUESSED: usize = 80;
/// The deepest a list or a quote moves to the right; one inside it stands below it.
const DEPTH_MAX: u8 = 8;

/// How a piece of text is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Style {
    /// `*so*`
    pub(super) is_emphasis: bool,
    /// `**so**`
    pub(super) is_strong: bool,
    /// `~~so~~`
    pub(super) is_struck: bool,
    /// `` `so` ``, and HTML.
    pub(super) is_code: bool,
}

/// A piece of text in one style.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Piece {
    pub(super) text: String,
    pub(super) style: Style,
    /// The address of the link it belongs to, as it stands in the note.
    pub(super) link: Option<Arc<str>>,
}

/// What a block is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum What {
    Heading(HeadingLevel, Vec<Piece>),
    Paragraph(Vec<Piece>),
    /// Lines that stay as they are: code, and HTML.
    Code(String),
    /// Rows of cells; the first is the head.
    Table(Vec<Vec<Vec<Piece>>>),
    Picture {
        /// As it stands in the note.
        address: String,
        /// What it shows, in words.
        name: String,
    },
    Rule,
}

/// A block of a note, from top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Block {
    /// How many lists it is inside.
    pub(super) lists: u8,
    /// How many quotes it is inside.
    pub(super) quotes: u8,
    /// What stands before it where it begins an entry of a list: `•`, `3.`, `[x]`.
    pub(super) marker: Option<String>,
    pub(super) what: What,
    /// How much work it is to lay out, about one for each byte.
    pub(super) weight: usize,
    /// How many lines it may have, a guess until it is laid out.
    pub(super) lines_guessed: u16,
}

/// The blocks of `note`, or a sentence that says why it is not drawn as a note.
pub(super) fn blocks_of(note: &str) -> Result<Vec<Block>, String> {
    let mut making = Making::default();
    for event in Parser::new_ext(note, Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS) {
        making.take(event);
        if making.is_too_much() {
            return Err("This note has more parts than can be drawn as a note. It is shown as text.".to_owned());
        }
    }
    making.end_paragraph();
    Ok(making.blocks)
}

/// A table while its cells come in.
#[derive(Default)]
struct MakingTable {
    rows: Vec<Vec<Vec<Piece>>>,
    /// How many cells it has so far.
    cells: usize,
}

/// A picture while the words for it come in.
struct MakingPicture {
    address: String,
    name: String,
}

/// The note as far as it was read.
#[derive(Default)]
struct Making {
    blocks: Vec<Block>,
    /// The number of the next entry of each list that is open; `None` in a list without numbers.
    lists: Vec<Option<u64>>,
    quotes: u32,
    marker: Option<String>,
    pieces: Vec<Piece>,
    /// How many pieces there were in all.
    pieces_made: usize,
    emphasis: u32,
    strong: u32,
    struck: u32,
    /// How many cells there were in all.
    cells_made: usize,
    /// How many bytes of text there were in all, written out.
    written: usize,
    /// How many pieces, and how many bytes, the paragraph or the table being made has.
    block_pieces: usize,
    block_bytes: usize,
    link: Option<Arc<str>>,
    /// The link that is open has an address too long to keep.
    is_link_left_out: bool,
    picture: Option<MakingPicture>,
    code: Option<String>,
    table: Option<MakingTable>,
}

impl Making {
    /// Whether the note passes a limit of what is drawn.
    fn is_too_much(&self) -> bool {
        let table_cells = self.table.as_ref().map_or(0, |table| table.cells);
        self.blocks.len() > BLOCKS_MAX
            || self.pieces_made > PIECES_MAX
            || self.cells_made > CELLS_MAX
            || self.written > NOTE_WRITTEN_MAX
            || table_cells > TABLE_CELLS_MAX
            || self.block_pieces > BLOCK_PIECES_MAX
            || self.block_bytes > BLOCK_BYTES_MAX
    }

    fn take(&mut self, event: Event<'_>) {
        match event {
            Event::Start(tag) => self.start(tag),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => self.text(&text, false),
            Event::Code(text) | Event::Html(text) | Event::InlineHtml(text) => self.text(&text, true),
            Event::InlineMath(text) | Event::DisplayMath(text) | Event::FootnoteReference(text) => self.text(&text, false),
            Event::SoftBreak => self.text(" ", false),
            Event::HardBreak => self.line_end(),
            Event::Rule => {
                self.end_paragraph();
                self.push(What::Rule);
            }
            Event::TaskListMarker(is_done) => self.marker = Some(if is_done { "[x]" } else { "[ ]" }.to_owned()),
        }
    }

    fn start(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Paragraph | Tag::Heading { .. } => self.end_paragraph(),
            Tag::BlockQuote(_) => {
                self.end_paragraph();
                self.quotes = self.quotes.saturating_add(1);
            }
            Tag::CodeBlock(kind) => self.start_code(&kind),
            Tag::HtmlBlock => {
                self.end_paragraph();
                self.code = Some(String::new());
            }
            Tag::List(first) => {
                self.end_paragraph();
                self.lists.push(first);
            }
            Tag::Item => {
                self.end_paragraph();
                self.marker = Some(self.next_marker());
            }
            Tag::Table(_) => {
                self.end_paragraph();
                self.table = Some(MakingTable::default());
            }
            Tag::TableHead | Tag::TableRow => self.start_row(),
            _ => self.start_inline(tag),
        }
    }

    fn start_code(&mut self, kind: &CodeBlockKind<'_>) {
        self.end_paragraph();
        // The language of a block is shown nowhere else.
        let language = match kind {
            CodeBlockKind::Fenced(language) if !language.is_empty() => format!("{}:\n", words(language)),
            CodeBlockKind::Fenced(_) | CodeBlockKind::Indented => String::new(),
        };
        self.code = Some(language);
    }

    fn start_row(&mut self) {
        if let Some(table) = &mut self.table {
            table.rows.push(Vec::new());
        }
    }

    /// What begins inside a paragraph, a heading or a cell.
    fn start_inline(&mut self, tag: Tag<'_>) {
        match tag {
            Tag::Emphasis => self.emphasis += 1,
            Tag::Strong => self.strong += 1,
            Tag::Strikethrough => self.struck += 1,
            Tag::Link { dest_url, .. } => {
                self.is_link_left_out = dest_url.len() > ADDRESS_BYTES_MAX;
                self.link = (!self.is_link_left_out).then(|| Arc::from(&*dest_url));
            }
            Tag::Image { dest_url, .. } => self.picture = Some(MakingPicture { address: dest_url.into_string(), name: String::new() }),
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Heading(level) => {
                let pieces = mem::take(&mut self.pieces);
                self.push(What::Heading(level, pieces));
            }
            TagEnd::BlockQuote(_) => {
                self.end_paragraph();
                self.quotes = self.quotes.saturating_sub(1);
            }
            TagEnd::CodeBlock | TagEnd::HtmlBlock => self.end_code(),
            TagEnd::List(_) => {
                self.end_paragraph();
                self.lists.pop();
            }
            TagEnd::Paragraph => self.end_paragraph(),
            TagEnd::Item => self.end_item(),
            TagEnd::Table => self.end_table(),
            TagEnd::TableCell => self.end_cell(),
            _ => self.end_inline(tag),
        }
    }

    fn end_code(&mut self) {
        if let Some(code) = self.code.take() {
            self.push_code(code.trim_end());
        }
    }

    fn end_item(&mut self) {
        self.end_paragraph();
        // An entry without anything in it still shows, and leaves its marker to no other block.
        if self.marker.is_some() {
            self.push(What::Paragraph(Vec::new()));
        }
    }

    fn end_table(&mut self) {
        if let Some(table) = self.table.take() {
            self.push(What::Table(table.rows));
        }
    }

    /// What ends inside a paragraph, a heading or a cell.
    fn end_inline(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Emphasis => self.emphasis = self.emphasis.saturating_sub(1),
            TagEnd::Strong => self.strong = self.strong.saturating_sub(1),
            TagEnd::Strikethrough => self.struck = self.struck.saturating_sub(1),
            TagEnd::Link => self.end_link(),
            TagEnd::Image => self.end_picture(),
            _ => {}
        }
    }

    fn text(&mut self, text: &str, is_code: bool) {
        if let Some(code) = &mut self.code {
            let before = code.len();
            for line in text.split_inclusive('\n') {
                code.push_str(&visible(line.trim_end_matches(['\n', '\r'])));
                if line.ends_with('\n') {
                    code.push('\n');
                }
            }
            self.written += code.len() - before;
        } else if let Some(picture) = &mut self.picture {
            picture.name.push_str(text);
        } else {
            self.piece(visible(text), is_code);
        }
    }

    fn line_end(&mut self) {
        match &mut self.picture {
            Some(picture) => picture.name.push(' '),
            None => self.piece("\n".to_owned(), false),
        }
    }

    /// Adds `text`, safe to show, to the last piece where that is written the same way.
    fn piece(&mut self, text: String, is_code: bool) {
        self.written += text.len();
        self.block_bytes += text.len();
        let style = Style {
            is_emphasis: self.emphasis > 0,
            is_strong: self.strong > 0,
            is_struck: self.struck > 0,
            is_code,
        };
        match self.pieces.last_mut() {
            Some(last) if last.style == style && last.link == self.link => last.text.push_str(&text),
            _ => {
                self.pieces_made += 1;
                self.block_pieces += 1;
                self.pieces.push(Piece { text, style, link: self.link.clone() });
            }
        }
    }

    /// A link without words shows its address, so that there is something to click.
    fn end_link(&mut self) {
        if mem::take(&mut self.is_link_left_out) {
            self.piece(
                format!(" (the address of this link is longer than {ADDRESS_BYTES_MAX} bytes and is left out)"),
                false,
            );
        }
        if let Some(address) = self.link.clone() {
            let has_words = self.pieces.last().is_some_and(|last| last.link == self.link);
            if !has_words {
                self.piece(words(&address), false);
            }
        }
        self.link = None;
    }

    /// A picture is a block of its own, and only its words where it stands in a table.
    fn end_picture(&mut self) {
        let Some(MakingPicture { address, name }) = self.picture.take() else {
            return;
        };
        let name = words(if name.trim().is_empty() { &address } else { &name });
        if address.len() > ADDRESS_BYTES_MAX {
            let why = format!("(picture: {name}, whose address is longer than {ADDRESS_BYTES_MAX} bytes and is left out)");
            self.piece(why, false);
            return;
        }
        if self.table.is_some() {
            self.piece(format!("(picture: {name})"), false);
            return;
        }
        self.end_paragraph();
        self.push(What::Picture { address, name });
    }

    fn end_cell(&mut self) {
        let cell = mem::take(&mut self.pieces);
        self.cells_made += 1;
        if let Some(table) = &mut self.table {
            table.cells += 1;
            if let Some(row) = table.rows.last_mut() {
                row.push(cell);
            }
        }
    }

    /// The text of an entry of a list comes without a paragraph, so this is called wherever one can end.
    fn end_paragraph(&mut self) {
        if !self.pieces.is_empty() {
            let pieces = mem::take(&mut self.pieces);
            self.push(What::Paragraph(pieces));
        }
    }

    fn next_marker(&mut self) -> String {
        match self.lists.last_mut() {
            Some(Some(number)) => {
                let marker = format!("{number}.");
                *number = number.saturating_add(1);
                marker
            }
            Some(None) | None => "•".to_owned(),
        }
    }

    /// Code as blocks that are each laid out quickly, cut at the end of a line where one is near.
    fn push_code(&mut self, code: &str) {
        let mut rest = code;
        while rest.len() > CODE_BYTES_MAX {
            let most = rest.floor_char_boundary(CODE_BYTES_MAX);
            let (head, _) = rest.split_at(most);
            let (part, after) = rest.split_at(head.rfind('\n').map_or(most, |end| end + 1));
            self.push(What::Code(part.strip_suffix('\n').unwrap_or(part).to_owned()));
            rest = after;
        }
        self.push(What::Code(rest.to_owned()));
    }

    fn push(&mut self, what: What) {
        let (pieces, bytes) = (mem::take(&mut self.block_pieces), mem::take(&mut self.block_bytes));
        let (weight, lines) = match &what {
            What::Code(code) => (code.len(), code.lines().count()),
            What::Table(rows) => (bytes + (pieces + rows.iter().map(Vec::len).sum::<usize>()) * PIECE_WEIGHT, rows.len()),
            _ => (bytes + pieces * PIECE_WEIGHT, 1 + bytes / LINE_BYTES_GUESSED),
        };
        let lists = u8::try_from(self.lists.len()).unwrap_or(DEPTH_MAX).min(DEPTH_MAX);
        let quotes = u8::try_from(self.quotes).unwrap_or(DEPTH_MAX).min(DEPTH_MAX);
        self.blocks.push(Block {
            lists,
            quotes,
            marker: self.marker.take(),
            what,
            weight: weight + PIECE_WEIGHT,
            lines_guessed: u16::try_from(lines.max(1)).unwrap_or(u16::MAX),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(pieces: &[Piece]) -> String {
        pieces.iter().map(|piece| piece.text.as_str()).collect()
    }

    fn blocks(note: &str) -> Vec<Block> {
        blocks_of(note).expect("a small note")
    }

    #[test]
    fn a_list_in_a_list_keeps_its_numbers_and_its_depth() {
        let made = blocks("3. three\n   - inner\n4. four\n\n- [x] done\n");
        let seen: Vec<_> = made.iter().map(|block| (block.lists, block.marker.as_deref())).collect();
        assert_eq!(seen, [(1, Some("3.")), (2, Some("•")), (1, Some("4.")), (1, Some("[x]"))]);
    }

    #[test]
    fn an_empty_entry_keeps_its_marker() {
        let made = blocks("1. a\n2.\n\nafter\n");
        let seen: Vec<_> = made.iter().map(|block| block.marker.as_deref()).collect();
        assert_eq!(seen, [Some("1."), Some("2."), None]);
    }

    #[test]
    fn html_is_text() {
        let made = blocks("<script>alert(1)</script>\n\nand <b>bold</b>\n");
        assert_eq!(made[0].what, What::Code("<script>alert(1)</script>".to_owned()));
        let What::Paragraph(pieces) = &made[1].what else {
            panic!("a paragraph: {made:?}")
        };
        assert_eq!(text_of(pieces), "and <b>bold</b>");
    }

    #[test]
    fn styles_links_and_pictures_are_told_apart() {
        let made = blocks("a *b* **c** ~~d~~ `e` [f](g.md) ![h](i.png) [](https://j.example)");
        let What::Paragraph(pieces) = &made[0].what else {
            panic!("a paragraph: {made:?}")
        };
        let style = |text: &str| pieces.iter().find(|piece| piece.text == text).expect(text).style;
        assert!(style("b").is_emphasis);
        assert!(style("c").is_strong);
        assert!(style("d").is_struck);
        assert!(style("e").is_code);
        assert_eq!(pieces.iter().find(|piece| piece.text == "f").expect("f").link.as_deref(), Some("g.md"));
        assert_eq!(made[1].what, What::Picture { address: "i.png".to_owned(), name: "h".to_owned() });
        let What::Paragraph(rest) = &made[2].what else {
            panic!("a paragraph: {made:?}")
        };
        assert!(text_of(rest).contains("https://j.example"), "a link without words shows its address");
    }

    #[test]
    fn a_table_has_its_head_first() {
        let made = blocks("| a | b |\n|---|---|\n| 1 | 2 |\n");
        let What::Table(rows) = &made[0].what else {
            panic!("a table: {made:?}")
        };
        let rows: Vec<Vec<String>> = rows.iter().map(|row| row.iter().map(|cell| text_of(cell)).collect()).collect();
        assert_eq!(rows, [["a", "b"], ["1", "2"]]);
    }

    #[test]
    fn direction_characters_are_written_out() {
        let made = blocks("a\u{202e}b\n\n```\nc\u{202e}\td\n```\n");
        let What::Paragraph(pieces) = &made[0].what else {
            panic!("a paragraph: {made:?}")
        };
        assert_eq!(text_of(pieces), r"a\u{202e}b");
        assert_eq!(made[1].what, What::Code(r"c\u{202e}    d".to_owned()));
    }

    #[test]
    fn a_long_address_is_kept_once_or_left_out() {
        let many = |address: &str| format!("[{}]({address})", "`a`b".repeat(500));
        let made = blocks(&many("https://a.example"));
        let What::Paragraph(pieces) = &made[0].what else {
            panic!("a paragraph: {made:?}")
        };
        let first = pieces[0].link.as_ref().expect("a link");
        assert!(pieces.iter().all(|piece| piece.link.as_ref().is_some_and(|link| Arc::ptr_eq(link, first))));
        let made = blocks(&many(&"x".repeat(200_000)));
        let What::Paragraph(pieces) = &made[0].what else {
            panic!("a paragraph: {made:?}")
        };
        assert!(pieces.iter().all(|piece| piece.link.is_none()));
        assert!(text_of(pieces).contains("longer than 2048 bytes"));
        let made = blocks(&format!("![a]({})", "x".repeat(200_000)));
        assert!(!made.iter().any(|block| matches!(block.what, What::Picture { .. })));
    }

    #[test]
    fn what_is_laid_out_at_once_is_bounded() {
        let made = blocks(&format!("```\n{}\n```\n", "some code\n".repeat(5_000)));
        assert!(made.iter().all(|block| block.weight <= CODE_BYTES_MAX + PIECE_WEIGHT));
        let code: usize = made
            .iter()
            .map(|block| {
                if let What::Code(code) = &block.what {
                    code.lines().count()
                } else {
                    0
                }
            })
            .sum();
        assert_eq!(code, 5_000, "no line is lost");
        let gap = format!("```\n{}\n\n\nb\n```\n", "a".repeat(CODE_BYTES_MAX - 3));
        let What::Code(first) = &blocks(&gap)[0].what else { panic!("code") };
        assert!(first.ends_with("a\n\n"), "the empty lines at the cut stay");
        assert!(blocks_of(&format!("```\n{}\n```\n", "\u{1}".repeat(250_000))).is_err(), "too long once written out");
        assert!(blocks_of(&"word ".repeat(10_000)).is_err(), "one paragraph");
        let links: String = (0..2_000).map(|number| format!("[a](b{number}) ")).collect();
        assert!(blocks_of(&links).is_err(), "links of one paragraph");
        let table = format!("|{0}\n|{1}\n{2}\n", "a|".repeat(10), "-|".repeat(10), format!("|{}\n", " |".repeat(10)).repeat(90));
        assert!(blocks_of(&table).is_ok());
        assert!(blocks_of(&table.repeat(5)).is_err(), "the empty cells of all tables count");
    }

    #[test]
    fn a_note_of_too_many_parts_is_refused_and_a_deep_one_is_not() {
        assert!(blocks_of(&"---\n\n".repeat(BLOCKS_MAX + 1)).is_err());
        assert!(blocks_of(&"*a* ".repeat(PIECES_MAX)).is_err());
        let deep = blocks(&format!("{} a", ">".repeat(200)));
        assert!(deep.iter().all(|block| block.quotes <= DEPTH_MAX));
    }
}
