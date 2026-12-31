//! The words, texts and marks of a DBC file, with their lines.

use crate::Fault;

/// A piece of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Token<'t> {
    pub(crate) kind: Kind<'t>,
    /// Its line, 1 the first.
    pub(crate) line: u32,
    /// Whether nothing but spaces stands before it on its line.
    pub(crate) is_first: bool,
}

/// What a [Token] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind<'t> {
    /// A name, a keyword or a number.
    Word(&'t str),
    /// What stands between two quotes; it may run over lines.
    Text(&'t str),
    /// One of `: | @ ( ) [ ] , ;`.
    Mark(char),
    /// A text whose end is missing; the rest of its line is passed over.
    OpenText,
}

/// The marks that end a word.
const MARKS: [char; 9] = [':', '|', '@', '(', ')', '[', ']', ',', ';'];

/// Reads a file token by token.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Tokens<'t> {
    rest: &'t str,
    line: u32,
    is_first: bool,
}

impl<'t> Tokens<'t> {
    pub(crate) const fn new(text: &'t str) -> Self {
        Self { rest: text, line: 1, is_first: true }
    }

    /// The line it stands in.
    pub(crate) const fn line(&self) -> u32 {
        self.line
    }

    /// The next token, not taken.
    pub(crate) fn peek(&self) -> Option<Token<'t>> {
        let mut ahead = *self;
        ahead.next()
    }

    /// The next token as a word, else that `what` should stand there.
    pub(crate) fn word(&mut self, what: &'static str) -> Result<&'t str, Fault> {
        match self.take(what)? {
            Kind::Word(word) => Ok(word),
            _ => Err(Fault::Expected(what)),
        }
    }

    /// The next token as a text in quotes.
    pub(crate) fn text(&mut self) -> Result<&'t str, Fault> {
        match self.take("a text in quotes")? {
            Kind::Text(text) => Ok(text),
            _ => Err(Fault::Expected("a text in quotes")),
        }
    }

    /// The next token, which must be `mark`; `what` says it in words.
    pub(crate) fn mark(&mut self, mark: char, what: &'static str) -> Result<(), Fault> {
        match self.take(what)? {
            Kind::Mark(found) if found == mark => Ok(()),
            _ => Err(Fault::Expected(what)),
        }
    }

    /// The next token as a number.
    pub(crate) fn number<N: core::str::FromStr>(&mut self, what: &'static str) -> Result<N, Fault> {
        self.word(what)?.parse().ok().ok_or(Fault::Expected(what))
    }

    /// The next token; one that is not there, or stands where a statement starts, is not taken.
    fn take(&mut self, what: &'static str) -> Result<Kind<'t>, Fault> {
        match self.peek() {
            Some(token) if !(token.is_first && is_keyword(token.kind)) => {
                self.next();
                match token.kind {
                    Kind::OpenText => Err(Fault::Expected("the end of a text in quotes")),
                    kind => Ok(kind),
                }
            }
            _ => Err(Fault::Expected(what)),
        }
    }

    /// Passes over the rest of a statement: up to a line that starts with the word of another.
    pub(crate) fn pass_statement(&mut self) {
        while let Some(token) = self.peek() {
            if token.is_first && is_keyword(token.kind) {
                return;
            }
            self.next();
        }
    }

    /// Passes over the list of `NS_`: the words of statements, each on a line of its own, up to the first statement.
    pub(crate) fn pass_names(&mut self) {
        while let Some(token) = self.peek() {
            if matches!(token.kind, Kind::Word("BS_" | "BU_" | "BO_")) {
                return;
            }
            self.next();
        }
    }

    /// The next number of a list and its name, `0 "Neutral"`; `None` at the semicolon that ends the list, or at the next
    /// statement: files leave the semicolon out, and nothing is lost by that.
    pub(crate) fn named_value(&mut self) -> Result<Option<(i64, &'t str)>, Fault> {
        match self.peek() {
            Some(token) if token.kind != Kind::Mark(';') && !(token.is_first && is_keyword(token.kind)) => {
                let value = self.number("a number or a semicolon")?;
                Ok(Some((value, self.text()?)))
            }
            _ => Ok(None),
        }
    }

    /// Passes over everything before the first character that `ends` picks, counting the lines.
    fn pass(&mut self, ends: impl FnMut(char) -> bool) -> &'t str {
        let (passed, rest) = self.rest.split_at(self.rest.find(ends).unwrap_or(self.rest.len()));
        let lines = passed.bytes().filter(|byte| *byte == b'\n').count();
        self.line = self.line.saturating_add(u32::try_from(lines).unwrap_or(u32::MAX));
        self.is_first = lines > 0 || (self.is_first && passed.trim().is_empty());
        self.rest = rest;
        passed
    }

    /// Passes over one character.
    fn pass_one(&mut self) {
        let mut is_passed = false;
        self.pass(|_| core::mem::replace(&mut is_passed, true));
    }
}

impl<'t> Iterator for Tokens<'t> {
    type Item = Token<'t>;

    fn next(&mut self) -> Option<Token<'t>> {
        self.pass(|c| !c.is_whitespace());
        let (line, is_first) = (self.line, self.is_first);
        let kind = match self.rest.chars().next()? {
            '"' => {
                self.pass_one();
                if self.rest.contains('"') {
                    let text = self.pass(|c| c == '"');
                    self.pass_one();
                    self.is_first = false;
                    Kind::Text(text)
                } else {
                    self.pass(|c| c == '\n');
                    Kind::OpenText
                }
            }
            mark if MARKS.contains(&mark) => {
                self.pass_one();
                Kind::Mark(mark)
            }
            _ => Kind::Word(self.pass(|c| c.is_whitespace() || c == '"' || MARKS.contains(&c))),
        };
        Some(Token { kind, line, is_first })
    }
}

/// The words a statement starts with.
const KEYWORDS: [&str; 30] = [
    "VERSION",
    "NS_",
    "BS_",
    "BU_",
    "BO_",
    "SG_",
    "EV_",
    "CM_",
    "VAL_",
    "VAL_TABLE_",
    "BA_",
    "BA_DEF_",
    "BA_DEF_DEF_",
    "BA_DEF_REL_",
    "BA_REL_",
    "BA_DEF_DEF_REL_",
    "BA_SGTYPE_",
    "BO_TX_BU_",
    "BU_SG_REL_",
    "BU_EV_REL_",
    "BU_BO_REL_",
    "CAT_",
    "CAT_DEF_",
    "ENVVAR_DATA_",
    "EV_DATA_",
    "FILTER",
    "SGTYPE_",
    "SIG_GROUP_",
    "SIG_VALTYPE_",
    "SG_MUL_VAL_",
];

/// Whether `kind` is a word a statement starts with.
pub(crate) fn is_keyword(kind: Kind<'_>) -> bool {
    matches!(kind, Kind::Word(word) if KEYWORDS.contains(&word))
}
