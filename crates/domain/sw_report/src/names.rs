//! What of this PC and its person never enters a report.

/// What stands for the home folder.
const HOME: &str = "~";
/// What stands for the user's name.
const USER: &str = "USER";
/// What stands for the host's name.
const HOST: &str = "HOST";

/// A name this long is replaced inside a longer word too, `ada_l` in `ada_l2`. A shorter one, `al`, would take words
/// apart that have nothing to do with it.
const INSIDE_WORD_CHARS_MIN: usize = 4;

/// Why the names of a PC cannot be replaced. No log line enters a report then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NameError {
    /// The system does not say where the home folder is.
    NoHome,
    /// The system does not say who the user is.
    NoUser,
    /// The system does not say what the PC is called.
    NoHost,
}

impl core::fmt::Display for NameError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::NoHome => "the system does not name the home folder, so it could not be taken out",
            Self::NoUser => "the system does not name the user, so the name could not be taken out",
            Self::NoHost => "the system does not name this PC, so its name could not be taken out",
        })
    }
}

impl core::error::Error for NameError {}

/// The home folder, the user and the host of this PC, to be replaced by `~`, `USER` and `HOST`.
///
/// Upper and lower case count as the same: Windows and host names do not tell them apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Names {
    /// What to look for and what stands for it, in the order they are replaced: the longest first.
    replaced: Vec<Replaced>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Replaced {
    name: Vec<char>,
    by: &'static str,
}

impl Names {
    /// The names as the system gives them. One it does not know is an error: a report must not say it is clean when
    /// nobody looked.
    pub fn new(home: &str, user: &str, host: &str) -> Result<Self, NameError> {
        let home = home.trim_end_matches(['/', '\\']);
        let (user, host) = (user.trim(), host.trim().trim_end_matches('.'));
        if home.is_empty() {
            return Err(NameError::NoHome);
        }
        if user.is_empty() {
            return Err(NameError::NoUser);
        }
        if host.is_empty() {
            return Err(NameError::NoHost);
        }
        let mut replaced = Vec::new();
        let mut add = |name: &str, by| {
            // as it is, escaped as in JSON, and as in the address of a file
            let written = [name.to_owned(), name.replace('\\', "\\\\"), name.replace('\\', "/")];
            let spaced = written.iter().map(|name| name.replace(' ', "%20"));
            for name in written.iter().cloned().chain(spaced) {
                let name: Vec<char> = name.chars().collect();
                if !replaced.iter().any(|known: &Replaced| known.name == name) {
                    replaced.push(Replaced { name, by });
                }
            }
        };
        add(home, HOME);
        add(host, HOST);
        // `ada-pc` of `ada-pc.example.org`
        if let Some((short, _)) = host.split_once('.')
            && !short.is_empty()
        {
            add(short, HOST);
        }
        add(user, USER);
        // the home folder ends with the user, and a host is often named after one
        replaced.sort_by_key(|known| (known.by != HOME, core::cmp::Reverse(known.name.len())));
        Ok(Self { replaced })
    }

    /// `text` with every name replaced.
    pub fn replace(&self, text: &str) -> String {
        let text: Vec<char> = text.chars().collect();
        let mut out = String::with_capacity(text.len());
        let mut at = 0;
        while let Some(&c) = text.get(at) {
            if let Some(found) = self.replaced.iter().find(|known| known.is_at(&text, at)) {
                out.push_str(found.by);
                at += found.name.len();
            } else {
                out.push(c);
                at += 1;
            }
        }
        out
    }
}

impl Replaced {
    /// Whether the name stands in `text` from `at` on.
    fn is_at(&self, text: &[char], at: usize) -> bool {
        let end = at + self.name.len();
        let Some(here) = text.get(at..end) else {
            return false;
        };
        if !here.iter().zip(&self.name).all(|(a, b)| a.to_lowercase().eq(b.to_lowercase())) {
            return false;
        }
        let is_in_word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
        let before = at.checked_sub(1).and_then(|before| text.get(before));
        let is_apart = !is_in_word(before) && !is_in_word(text.get(end));
        if self.by == HOME {
            // `/home/ada` is not the start of `/home/adam`
            return !is_in_word(text.get(end));
        }
        is_apart || self.name.len() >= INSIDE_WORD_CHARS_MIN
    }
}
