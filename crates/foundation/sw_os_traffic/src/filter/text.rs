//! Reads the text of a filter.

use super::{Compare, FilterError, Of, Size, Test, Tree};
use core::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use core::str::FromStr;
use ww_si::Bytes;

/// Most parentheses and `not` within each other.
const DEPTH_MAX: usize = 32;

/// The kinds of what a frame carries.
const IPV4: u32 = 0x0800;
const IPV6: u32 = 0x86dd;
const ARP: u32 = 0x0806;
/// The numbers of what IP carries.
const ICMP: u32 = 1;
const TCP: u32 = 6;
const UDP: u32 = 17;
const ICMPV6: u32 = 58;
/// The words that name a protocol.
const PROTOCOLS: [&str; 7] = ["ip", "ip6", "arp", "tcp", "udp", "icmp", "icmp6"];
/// The words that begin what is said of a packet, also behind a protocol.
const SAID: [&str; 7] = ["src", "dst", "host", "net", "port", "portrange", "proto"];
/// The words that a condition begins with, for a message.
const KNOWN: &str = "one of host, net, port, portrange, proto, src, dst, tcp, udp, icmp, icmp6, ip, ip6, arp";

/// Which end of a packet is meant.
#[derive(Clone, Copy)]
enum End {
    Source,
    Destination,
    Either,
}

/// The tree of `text`; `None` where it has no words.
pub(super) fn read(text: &str) -> Result<Option<Tree>, FilterError> {
    let mut words = Words { left: words(text), end: text.len(), depth: 0 };
    if words.left.is_empty() {
        return Ok(None);
    }
    let tree = words.any()?;
    match words.next() {
        Some((at, word)) => Err(wrong(at, format!("\"{word}\" is one word too many: join conditions with and, or"))),
        None => Ok(Some(tree)),
    }
}

fn wrong(at: usize, why: impl Into<String>) -> FilterError {
    // no text is longer than FILTER_TEXT_MAX
    FilterError {
        at: Bytes::new(u32::try_from(at).unwrap_or(u32::MAX)),
        why: why.into(),
    }
}

/// The words of `text` in reverse, each with its place. `(`, `)` and `!` stand alone.
fn words(text: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    let mut begun = None;
    for (at, letter) in text.char_indices() {
        let is_alone = matches!(letter, '(' | ')' | '!');
        if letter.is_whitespace() || is_alone {
            if let Some(from) = begun.take() {
                words.push((from, text.get(from..at).unwrap_or_default()));
            }
        } else {
            begun.get_or_insert(at);
        }
        if is_alone {
            words.push((at, text.get(at..at.saturating_add(1)).unwrap_or_default()));
        }
    }
    if let Some(from) = begun {
        words.push((from, text.get(from..).unwrap_or_default()));
    }
    words.reverse();
    words
}

/// The words not read yet.
struct Words<'t> {
    /// The next one is the last.
    left: Vec<(usize, &'t str)>,
    /// How long the text is.
    end: usize,
    depth: usize,
}

impl<'t> Words<'t> {
    fn next(&mut self) -> Option<(usize, &'t str)> {
        self.left.pop()
    }

    /// Takes the next word where it is one of `words`.
    fn takes(&mut self, words: &[&str]) -> bool {
        let is_next = self.left.last().is_some_and(|(_, word)| words.contains(word));
        if is_next {
            self.left.pop();
        }
        is_next
    }

    /// The next word, which has to be `what`.
    fn needs(&mut self, what: &str) -> Result<(usize, &'t str), FilterError> {
        self.next().ok_or_else(|| wrong(self.end, format!("the filter ends where it needs {what}")))
    }

    fn any(&mut self) -> Result<Tree, FilterError> {
        let first = self.all()?;
        let mut trees = vec![first];
        while self.takes(&["or", "||"]) {
            trees.push(self.all()?);
        }
        Ok(one_or(trees, Tree::Any))
    }

    fn all(&mut self) -> Result<Tree, FilterError> {
        let first = self.one()?;
        let mut trees = vec![first];
        while self.takes(&["and", "&&"]) {
            trees.push(self.one()?);
        }
        Ok(one_or(trees, Tree::All))
    }

    /// A condition, one in parentheses, or what it is not.
    fn one(&mut self) -> Result<Tree, FilterError> {
        let (at, word) = self.needs("a condition")?;
        if self.depth >= DEPTH_MAX {
            return Err(wrong(at, "too many conditions within each other"));
        }
        self.depth = self.depth.saturating_add(1);
        let tree = match word {
            "not" | "!" => Tree::Not(Box::new(self.one()?)),
            "(" => {
                let tree = self.any()?;
                let (at, closing) = self.needs("a closing parenthesis")?;
                if closing != ")" {
                    return Err(wrong(at, "here a closing parenthesis, and, or or is missing"));
                }
                tree
            }
            word => self.condition(at, word)?,
        };
        self.depth = self.depth.saturating_sub(1);
        Ok(tree)
    }

    /// The condition that begins with `word`: a protocol, what is said of a packet, or both.
    fn condition(&mut self, at: usize, word: &'t str) -> Result<Tree, FilterError> {
        if !PROTOCOLS.contains(&word) {
            return self.said((at, word));
        }
        let protocol = protocol(word);
        if !self.left.last().is_some_and(|(_, next)| SAID.contains(next)) {
            return Ok(protocol);
        }
        let next = self.needs("a condition")?;
        Ok(Tree::All(vec![protocol, self.said(next)?]))
    }

    /// What `word` and those after it say of a packet, whatever its protocol.
    fn said(&mut self, (at, word): (usize, &str)) -> Result<Tree, FilterError> {
        match word {
            "src" => self.of_end(End::Source),
            "dst" => self.of_end(End::Destination),
            "proto" => Ok(carries(u32::from(self.number::<u8>("the number of a protocol, 0 to 255")?))),
            word => self.what(End::Either, (at, word)),
        }
    }

    /// The rest of a condition on `end` alone.
    fn of_end(&mut self, end: End) -> Result<Tree, FilterError> {
        let next = self.needs("host, net, port or portrange")?;
        self.what(end, next)
    }

    /// What `end` has to be, as `word` and those after it say.
    fn what(&mut self, end: End, (at, word): (usize, &str)) -> Result<Tree, FilterError> {
        Ok(match word {
            "host" => net(self.address(false)?, end),
            "net" => net(self.address(true)?, end),
            "port" => {
                let port = self.number("a port, 0 to 65535")?;
                ports(end, (port, port))
            }
            "portrange" => ports(end, self.range()?),
            word => return Err(wrong(at, format!("\"{word}\" is not known here: a condition begins with {KNOWN}"))),
        })
    }

    fn number<T: FromStr>(&mut self, what: &str) -> Result<T, FilterError> {
        let (at, word) = self.needs(what)?;
        word.parse().ok().ok_or_else(|| wrong(at, format!("\"{word}\" is not {what}")))
    }

    fn range(&mut self) -> Result<(u16, u16), FilterError> {
        let what = "two ports with a hyphen between, such as 6000-6010";
        let (at, word) = self.needs(what)?;
        let ends = word.split_once('-').and_then(|(from, to)| Some((from.parse().ok()?, to.parse().ok()?)));
        ends.filter(|(from, to)| from <= to).ok_or_else(|| wrong(at, format!("\"{word}\" is not {what}")))
    }

    /// An address and how many of its bits count: all of them, or as many as it says where it `is_net`.
    fn address(&mut self, is_net: bool) -> Result<(IpAddr, u32), FilterError> {
        let what = if is_net { "a network such as 10.0.0.0/8" } else { "an IP address" };
        let (at, word) = self.needs(what)?;
        let bad = || wrong(at, format!("\"{word}\" is not {what}: names are not looked up"));
        let (address, bits) = match word.split_once('/').filter(|_| is_net) {
            Some((address, bits)) => (address, Some(bits.parse::<u32>().ok().ok_or_else(bad)?)),
            None => (word, None),
        };
        let address: IpAddr = address.parse().ok().ok_or_else(bad)?;
        let most = if address.is_ipv4() { Ipv4Addr::BITS } else { Ipv6Addr::BITS };
        let bits = bits.unwrap_or(most);
        if bits > most {
            return Err(bad());
        }
        Ok((address, bits))
    }
}

/// `trees` joined by `join`, or the only one.
fn one_or(mut trees: Vec<Tree>, join: fn(Vec<Tree>) -> Tree) -> Tree {
    match trees.pop() {
        Some(only) if trees.is_empty() => only,
        last => {
            trees.extend(last);
            join(trees)
        }
    }
}

fn kind(kind: u32) -> Tree {
    Tree::Is(Test::equal(Of::Kind, kind))
}

fn byte(at: u32, to: u32) -> Tree {
    Tree::Is(Test::equal(Of::Net { at, size: Size::Byte }, to))
}

/// IP that carries protocol `number`. Of IPv6 the first header behind the fixed one counts.
fn carries(number: u32) -> Tree {
    Tree::Any(vec![
        Tree::All(vec![kind(IPV4), byte(9, number)]),
        Tree::All(vec![kind(IPV6), byte(6, number)]),
    ])
}

/// The protocol that `word` of [PROTOCOLS] names.
fn protocol(word: &str) -> Tree {
    match word {
        "ip" => kind(IPV4),
        "ip6" => kind(IPV6),
        "arp" => kind(ARP),
        "tcp" => carries(TCP),
        "udp" => carries(UDP),
        "icmp" => Tree::All(vec![kind(IPV4), byte(9, ICMP)]),
        _ => Tree::All(vec![kind(IPV6), byte(6, ICMPV6)]),
    }
}

/// `end` of what is at `source` or at `destination`.
fn of_end<T>(end: End, (source, destination): (T, T), is: impl Fn(T) -> Tree) -> Tree {
    match end {
        End::Source => is(source),
        End::Destination => is(destination),
        End::Either => Tree::Any(vec![is(source), is(destination)]),
    }
}

/// An `end` in the network of the first `bits` of `address`.
fn net((address, bits): (IpAddr, u32), end: End) -> Tree {
    match address {
        IpAddr::V4(address) => {
            let of = |at| words_at(at, &[address.to_bits()], bits);
            // an address stands in IPv4 and in the question of ARP
            Tree::Any(vec![
                Tree::All(vec![kind(IPV4), of_end(end, (12, 16), of)]),
                Tree::All(vec![kind(ARP), of_end(end, (14, 24), of)]),
            ])
        }
        IpAddr::V6(address) => {
            let all = address.to_bits();
            let words = [96, 64, 32, 0].map(|shift| u32::try_from((all >> shift) & u128::from(u32::MAX)).unwrap_or(0));
            Tree::All(vec![kind(IPV6), of_end(end, (8, 24), |at| words_at(at, &words, bits))])
        }
    }
}

/// The first `bits` from `at` on are those of `words`.
fn words_at(at: u32, words: &[u32], bits: u32) -> Tree {
    let tests = (0..).zip(words).filter_map(|(number, word)| {
        let left = bits.saturating_sub(number * u32::BITS).min(u32::BITS);
        // a shift by all 32 bits has no result: no bit counts then
        let mask = u32::MAX.checked_shl(u32::BITS - left)?;
        let of = Of::Net { at: at + number * 4, size: Size::Word };
        Some(Tree::Is(Test { of, mask, compare: Compare::Equal, to: word & mask }))
    });
    // of no bits it is always so
    Tree::All(tests.collect())
}

/// An `end` of TCP or UDP with a port of `range`. Only the first piece of a packet that was cut in pieces has ports.
fn ports(end: End, range: (u16, u16)) -> Tree {
    let is_first = Tree::Is(Test {
        of: Of::Net { at: 6, size: Size::Half },
        mask: 0x1fff,
        compare: Compare::Equal,
        to: 0,
    });
    let has_ports = |at| Tree::Any(vec![byte(at, TCP), byte(at, UDP)]);
    let of = |of: Of| in_range(of, range);
    Tree::Any(vec![
        Tree::All(vec![kind(IPV4), has_ports(9), is_first, of_end(end, (0, 2), |at| of(Of::Behind { at }))]),
        Tree::All(vec![
            kind(IPV6),
            has_ports(6),
            of_end(end, (40, 42), |at| of(Of::Net { at, size: Size::Half })),
        ]),
    ])
}

/// The number `of` is one of `range`.
fn in_range(of: Of, (from, to): (u16, u16)) -> Tree {
    if from == to {
        return Tree::Is(Test::equal(of, from.into()));
    }
    let at_least = |least: u32| Tree::Is(Test { of, mask: u32::MAX, compare: Compare::AtLeast, to: least });
    let past = u32::from(to).saturating_add(1);
    Tree::All(vec![at_least(from.into()), Tree::Not(Box::new(at_least(past)))])
}
