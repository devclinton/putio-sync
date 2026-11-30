//! Reading a Torznab answer (feature 068): the result list of `t=search` and the
//! capabilities of `t=caps`, as Prowlarr and Jackett write them.
//!
//! The server and the indexers behind it are not trusted. The reader is `quick-xml`,
//! which never fetches an external entity or DTD and expands no entity of its own; here
//! a document with a `<!DOCTYPE>` is refused outright, and so is any entity reference
//! that is not one of XML's five. The body is size-capped by the caller
//! ([`super::client`]), and this module caps the number of items, the depth, and the
//! length of every field it keeps.

use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::magnet;

/// Deepest element nesting read; a feed is four deep
const MAX_DEPTH: usize = 32;
/// Longest title kept, in characters
const MAX_TITLE: usize = 300;
/// Longest indexer name kept, in characters
const MAX_NAME: usize = 80;
/// Longest link or magnet kept, in bytes; a longer one is dropped
const MAX_URL: usize = 8 * 1024;
/// Most text read for one element before the rest is ignored
const MAX_TEXT: usize = 16 * 1024;
/// Most categories kept from a caps answer
const MAX_CATEGORIES: usize = 200;

/// One search result
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Release {
    pub title: String,
    /// Bytes
    pub size: Option<u64>,
    pub seeders: Option<u64>,
    /// Peers that are not seeders, when the feed says
    pub leechers: Option<u64>,
    /// Unix seconds
    pub published: Option<i64>,
    pub indexer: Option<String>,
    /// 40 lower-case hex characters
    pub info_hash: Option<String>,
    /// A `magnet:?` link with a valid info hash
    pub magnet: Option<String>,
    /// The http(s) download link. On Prowlarr it carries the API key, so it is never
    /// shown, logged or sent anywhere but that server.
    pub link: Option<String>,
}

/// What `t=caps` says
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Caps {
    /// The server's name for itself, when it gives one
    pub title: Option<String>,
    /// Whether plain `t=search` is offered (absent means yes)
    pub search: bool,
    /// Top-level categories: id and name
    pub categories: Vec<(u32, String)>,
}

/// Why an answer could not be used. No variant holds any of the server's text except
/// [`ParseError::Server`], whose description is cut short and stripped of controls.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    /// Not well-formed XML
    #[error("the answer is not valid XML")]
    Xml,
    /// A `<!DOCTYPE>` or an entity beyond XML's own: never expanded
    #[error("the answer declares or uses XML entities, which are not read")]
    Entities,
    /// Nested deeper than a feed ever is
    #[error("the answer is nested too deeply")]
    Depth,
    /// Well-formed, but not a Torznab answer
    #[error("the answer is not a Torznab feed")]
    NotFeed,
    /// The server's own `<error code=".." description=".."/>`. The description is the
    /// server's wording, kept for the caller to read but never printed with the error.
    #[error("the search server answered with Torznab error {code}")]
    Server { code: u32, description: String },
}

impl ParseError {
    /// Whether the server refused the API key (Torznab codes 100 to 102)
    pub fn is_key(&self) -> bool {
        matches!(
            self,
            ParseError::Server {
                code: 100..=102,
                ..
            }
        )
    }
}

/// `text` without control characters, trimmed and cut to `max` characters
fn clean(text: &str, max: usize) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    cleaned.trim().chars().take(max).collect()
}

/// The part of an element or attribute name after its namespace prefix, lower case
fn local(name: &str) -> String {
    name.rsplit(':').next().unwrap_or(name).to_ascii_lowercase()
}

fn attr(e: &BytesStart<'_>, name: &str) -> Option<String> {
    e.attributes().flatten().find_map(|a| {
        (local(a.key.as_ref()) == name)
            .then(|| {
                a.normalized_value(XmlVersion::Implicit1_0)
                    .ok()
                    .map(|v| v.to_string())
            })
            .flatten()
    })
}

/// One `&name;` or `&#N;` reference: XML's five entities and character references only
fn resolve_ref(r: &BytesRef<'_>) -> Result<char, ParseError> {
    if let Some(c) = r.resolve_char_ref().map_err(|_| ParseError::Xml)? {
        return Ok(c);
    }
    match &**r {
        "lt" => Ok('<'),
        "gt" => Ok('>'),
        "amp" => Ok('&'),
        "apos" => Ok('\''),
        "quot" => Ok('"'),
        _ => Err(ParseError::Entities),
    }
}

/// An http(s) address short enough to keep
fn http_url(value: &str) -> Option<String> {
    let value = value.trim();
    let ok = value.len() <= MAX_URL
        && (value.starts_with("http://") || value.starts_with("https://"))
        && reqwest::Url::parse(value).is_ok();
    ok.then(|| value.to_string())
}

/// A magnet link with a valid info hash, short enough to keep
fn magnet_link(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() <= MAX_URL && magnet::from_magnet(value).is_some()).then(|| value.to_string())
}

fn hex_hash(value: &str) -> Option<String> {
    let value = value.trim();
    (value.len() == 40 && value.bytes().all(|b| b.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

fn number(value: &str) -> Option<u64> {
    value.trim().parse().ok()
}

/// RFC 2822 (what RSS uses) or RFC 3339, as Unix seconds
fn date(value: &str) -> Option<i64> {
    let value = value.trim();
    chrono::DateTime::parse_from_rfc2822(value)
        .or_else(|_| chrono::DateTime::parse_from_rfc3339(value))
        .ok()
        .map(|d| d.timestamp())
}

/// The item being read
#[derive(Default)]
struct Draft {
    release: Release,
    peers: Option<u64>,
    /// `<link>`, `<enclosure url>` and `<guid>` in the order of trust for a download
    enclosure: Option<String>,
    link: Option<String>,
    guid: Option<String>,
}

impl Draft {
    fn text(&mut self, element: &str, text: &str) {
        match element {
            "title" => self.release.title = clean(text, MAX_TITLE),
            "size" => self.release.size = self.release.size.or(number(text)),
            "pubdate" => self.release.published = date(text),
            "link" => self.link = Some(text.trim().to_string()),
            "guid" => self.guid = Some(text.trim().to_string()),
            "jackettindexer" | "prowlarrindexer" | "indexer" => {
                let name = clean(text, MAX_NAME);
                if !name.is_empty() {
                    self.release.indexer = Some(name);
                }
            }
            _ => {}
        }
    }

    fn open(&mut self, element: &str, e: &BytesStart<'_>) {
        match element {
            "enclosure" => {
                self.enclosure = attr(e, "url");
                if self.release.size.is_none() {
                    self.release.size = attr(e, "length").as_deref().and_then(number);
                }
            }
            // <torznab:attr name=".." value=".."/>, and newznab's spelling of the same
            "attr" => {
                let (Some(name), Some(value)) = (attr(e, "name"), attr(e, "value")) else {
                    return;
                };
                match name.to_ascii_lowercase().as_str() {
                    "seeders" => self.release.seeders = number(&value),
                    "peers" => self.peers = number(&value),
                    "leechers" => self.release.leechers = number(&value),
                    "size" => self.release.size = number(&value).or(self.release.size),
                    "infohash" => self.release.info_hash = hex_hash(&value),
                    "magneturl" => self.release.magnet = magnet_link(&value),
                    _ => {}
                }
            }
            _ => {}
        }
    }

    /// The finished release; `None` without a title
    fn finish(mut self) -> Option<Release> {
        if self.release.title.is_empty() {
            return None;
        }
        // A magnet can also come as the enclosure, the link or the guid
        for candidate in [&self.enclosure, &self.link, &self.guid]
            .into_iter()
            .flatten()
        {
            if self.release.magnet.is_none() && candidate.starts_with("magnet:") {
                self.release.magnet = magnet_link(candidate);
            }
        }
        self.release.link = [&self.enclosure, &self.link]
            .into_iter()
            .flatten()
            .find_map(|c| http_url(c));
        // The hash a magnet names wins over the attribute: it is what would be added
        if let Some((hash, _)) = self.release.magnet.as_deref().and_then(magnet::from_magnet) {
            self.release.info_hash = Some(hash);
        }
        if self.release.leechers.is_none() {
            // Torznab's `peers` counts seeders too
            self.release.leechers = match (self.peers, self.release.seeders) {
                (Some(peers), Some(seeders)) => Some(peers.saturating_sub(seeders)),
                _ => None,
            };
        }
        Some(self.release)
    }
}

/// The server's `<error>` element, when the document is one
fn server_error(e: &BytesStart<'_>) -> ParseError {
    ParseError::Server {
        code: attr(e, "code")
            .and_then(|c| c.trim().parse().ok())
            .unwrap_or(0),
        description: clean(&attr(e, "description").unwrap_or_default(), 120),
    }
}

/// The results of a `t=search` answer, at most `cap` of them. A feed with no items is
/// an empty list; an `<error>` answer, a DOCTYPE, an unknown entity or a document that is
/// not a feed is an error.
pub fn parse_search(body: &str, cap: usize) -> Result<Vec<Release>, ParseError> {
    let mut reader = Reader::from_str(body);
    let mut out = Vec::new();
    let mut depth = 0usize;
    let mut root: Option<String> = None;
    let mut item: Option<Draft> = None;
    // The element directly inside the item that text belongs to, and its text so far
    let mut field: Option<(String, String)> = None;
    loop {
        let event = reader.read_event().map_err(|_| ParseError::Xml)?;
        match event {
            Event::DocType(_) => return Err(ParseError::Entities),
            Event::Start(ref e) | Event::Empty(ref e) => {
                let empty = matches!(event, Event::Empty(_));
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(ParseError::Depth);
                }
                let name = local(e.name().as_ref());
                if depth == 1 {
                    match name.as_str() {
                        "error" => return Err(server_error(e)),
                        "rss" | "feed" => root = Some(name.clone()),
                        _ => return Err(ParseError::NotFeed),
                    }
                }
                if item.is_none() && name == "item" && !empty {
                    if out.len() >= cap {
                        break;
                    }
                    item = Some(Draft::default());
                    // The item's own depth; its fields are one deeper
                    field = None;
                } else if let Some(draft) = item.as_mut() {
                    draft.open(&name, e);
                    if !empty && field.is_none() {
                        field = Some((name, String::new()));
                    }
                }
                if empty {
                    depth -= 1;
                }
            }
            Event::Text(t) => {
                if let Some((_, text)) = field.as_mut() {
                    if text.len() < MAX_TEXT {
                        text.push_str(&t.xml10_content());
                    }
                }
            }
            Event::CData(t) => {
                if let Some((_, text)) = field.as_mut() {
                    if text.len() < MAX_TEXT {
                        text.push_str(&t.xml10_content());
                    }
                }
            }
            Event::GeneralRef(r) => {
                let c = resolve_ref(&r)?;
                if let Some((_, text)) = field.as_mut() {
                    if text.len() < MAX_TEXT {
                        text.push(c);
                    }
                }
            }
            Event::End(e) => {
                let name = local(e.name().as_ref());
                depth = depth.saturating_sub(1);
                match field.take() {
                    Some((element, text)) if element == name => {
                        if let Some(draft) = item.as_mut() {
                            draft.text(&element, &text);
                        }
                    }
                    // A child of a field closed: keep reading the field
                    Some(open) if name != "item" => field = Some(open),
                    _ => {}
                }
                if name == "item" {
                    if let Some(release) = item.take().and_then(Draft::finish) {
                        out.push(release);
                    }
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if root.is_none() {
        return Err(ParseError::NotFeed);
    }
    Ok(out)
}

/// What a `t=caps` answer says. An `<error>` answer is an error, as in [`parse_search`].
pub fn parse_caps(body: &str) -> Result<Caps, ParseError> {
    let mut reader = Reader::from_str(body);
    let mut caps = Caps {
        search: true,
        ..Default::default()
    };
    let mut depth = 0usize;
    let mut saw_caps = false;
    let mut in_searching = false;
    loop {
        let event = reader.read_event().map_err(|_| ParseError::Xml)?;
        match event {
            Event::DocType(_) => return Err(ParseError::Entities),
            Event::Start(ref e) | Event::Empty(ref e) => {
                depth += 1;
                if depth > MAX_DEPTH {
                    return Err(ParseError::Depth);
                }
                let name = local(e.name().as_ref());
                if depth == 1 {
                    match name.as_str() {
                        "error" => return Err(server_error(e)),
                        "caps" => saw_caps = true,
                        _ => return Err(ParseError::NotFeed),
                    }
                }
                match (depth, name.as_str()) {
                    (2, "server") => {
                        caps.title = attr(e, "title")
                            .map(|t| clean(&t, MAX_NAME))
                            .filter(|t| !t.is_empty());
                    }
                    (2, "searching") => in_searching = true,
                    (3, "search") if in_searching => {
                        caps.search = attr(e, "available")
                            .is_none_or(|a| !a.trim().eq_ignore_ascii_case("no"));
                    }
                    (3, "category") if caps.categories.len() < MAX_CATEGORIES => {
                        let id = attr(e, "id").and_then(|i| i.trim().parse().ok());
                        let name = attr(e, "name").map(|n| clean(&n, MAX_NAME));
                        if let (Some(id), Some(name)) = (id, name) {
                            caps.categories.push((id, name));
                        }
                    }
                    _ => {}
                }
                if matches!(event, Event::Empty(_)) {
                    if depth == 2 {
                        in_searching = false;
                    }
                    depth -= 1;
                }
            }
            Event::GeneralRef(r) => {
                resolve_ref(&r)?;
            }
            Event::End(_) => {
                if depth == 2 {
                    in_searching = false;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    if !saw_caps {
        return Err(ParseError::NotFeed);
    }
    Ok(caps)
}
