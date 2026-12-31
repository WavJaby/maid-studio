//! How messages reach the watch. `Route` is all the rest of the mod knows; `Relay` is the backend between: connection, sign-in, its own texts,
//! close codes, when to try again. The socket under it and the time are handed in.
use std::net::{Ipv4Addr, SocketAddrV4};
use std::time::Duration;

#[derive(Debug, PartialEq)]
pub enum News {
    /// The watch is reachable, or not any more.
    Watch(bool),
    Message(Vec<u8>),
    /// Stopped by the other side for good: another mod took the place, or the key is wrong.
    Replaced,
    Refused,
}

pub trait Route {
    /// Once a tick. `wanted` false closes at once.
    fn step(&mut self, socket: &mut dyn Socket, wanted: bool, now: Duration) -> Vec<News>;
    /// False = not taken, offer it again.
    fn send(&mut self, socket: &mut dyn Socket, message: &[u8]) -> bool;
}

/// A WebSocket client; at most one connection at a time matters, `ticket` tells it from earlier ones.
pub trait Socket {
    fn open(&mut self, to: &Dial) -> Option<u64>;
    fn text(&mut self, ticket: u64, text: &str) -> Sent;
    fn binary(&mut self, ticket: u64, data: &[u8]) -> Sent;
    fn close(&mut self, ticket: u64);
    /// What happened since the last call, in order.
    fn events(&mut self) -> Vec<(u64, Event)>;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sent {
    Yes,
    /// Its queue is full.
    Busy,
    Gone,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Open,
    Text(String),
    Binary(Vec<u8>),
    /// Without a code: never came up.
    Closed(Option<u16>),
}

const REPLACED: u16 = 4000;
const REFUSED: u16 = 4003;
/// Pause before the next try: doubles from the first to the last, back to the first after a connection that lasted `STEADY`.
pub const FIRST: Duration = Duration::from_secs(5);
pub const LAST: Duration = Duration::from_secs(300);
pub const STEADY: Duration = Duration::from_secs(60);
/// Connecting and signing in together; the socket itself gives up after 10 s.
pub const ANSWER: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, PartialEq)]
enum State {
    Off,
    Wait(Duration),
    /// Opened at; no answer yet.
    Joining(u64, Duration),
    /// Signed in at.
    On(u64, Duration),
    /// Until `wanted` was false once.
    Stopped,
}

/// Where the relay is. No Debug: an address may not reach a log.
#[derive(Clone, PartialEq)]
pub enum Dial {
    /// Encrypted, through the game's socket.
    Game(String),
    /// Through our own socket, at this parsed address of this PC; the path is empty or starts with `/`.
    Local { address: SocketAddrV4, path: String },
}

/// The key travels unencrypted to a `ws://` address, so that is 127.0.0.1 written as such and nothing else: no name, no user part, no
/// other 127.x, compared after parsing, never by how the url begins.
fn dial(url: String) -> Option<Dial> {
    if url.starts_with("wss://") {
        return Some(Dial::Game(url));
    }
    let rest = url.strip_prefix("ws://")?;
    let (authority, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let address: SocketAddrV4 = authority.parse().ok()?;
    let plain = path.bytes().all(|b| b.is_ascii_graphic() && b != b'#');
    (*address.ip() == Ipv4Addr::LOCALHOST && address.port() != 0 && plain).then(|| Dial::Local { address, path: path.to_owned() })
}

/// Address and key. No Debug: neither may reach a log.
pub struct Access {
    to: Dial,
    key: String,
}

impl Access {
    /// Two lines `url=` and `key=`; the key travels encrypted or stays on this PC.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        let field = |name: &str| text.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim().to_owned()).filter(|v| !v.is_empty());
        let (url, key) = (field("url").ok_or("no url")?, field("key").ok_or("no key")?);
        dial(url).map(|to| Self { to, key }).ok_or("the url is neither wss:// nor ws://127.0.0.1:port")
    }
}

pub struct Relay {
    access: Access,
    state: State,
    pause: Duration,
}

impl Relay {
    pub fn new(access: Access) -> Self {
        Self { access, state: State::Off, pause: FIRST }
    }

    /// The relay is on this PC: our own socket, not the game's.
    pub fn local(&self) -> bool {
        matches!(self.access.to, Dial::Local { .. })
    }

    /// Lost or never there: again after a pause that grows. Told only if the watch may have been there.
    fn lost(&mut self, now: Duration, news: &mut Vec<News>) {
        if let State::On(_, since) = self.state {
            news.push(News::Watch(false));
            if now.saturating_sub(since) >= STEADY {
                self.pause = FIRST;
            }
        }
        self.state = State::Wait(now + self.pause);
        self.pause = (self.pause * 2).min(LAST);
    }

    fn happened(&mut self, socket: &mut dyn Socket, event: Event, now: Duration, news: &mut Vec<News>) {
        match (self.state, event) {
            (State::Joining(ticket, _), Event::Open) => {
                if socket.text(ticket, &format!(r#"{{"type":"auth","key":{}}}"#, quoted(&self.access.key))) != Sent::Yes {
                    self.lost(now, news);
                }
            }
            (State::Joining(ticket, _) | State::On(ticket, _), Event::Text(text)) => {
                if let Some(connected) = device(&text) {
                    if let State::Joining(..) = self.state {
                        self.state = State::On(ticket, now);
                    }
                    news.push(News::Watch(connected));
                }
            }
            (State::On(..), Event::Binary(data)) => news.push(News::Message(data)),
            (_, Event::Closed(Some(code @ (REPLACED | REFUSED)))) => {
                if let State::On(..) = self.state {
                    news.push(News::Watch(false));
                }
                self.state = State::Stopped;
                news.push(if code == REFUSED { News::Refused } else { News::Replaced });
            }
            (_, Event::Closed(_)) => self.lost(now, news),
            _ => {}
        }
    }
}

impl Route for Relay {
    fn step(&mut self, socket: &mut dyn Socket, wanted: bool, now: Duration) -> Vec<News> {
        let mut news = Vec::new();
        for (from, event) in socket.events() {
            if let State::Joining(ticket, _) | State::On(ticket, _) = self.state
                && ticket == from
            {
                self.happened(socket, event, now, &mut news);
            }
        }
        if !wanted {
            if let State::Joining(ticket, _) | State::On(ticket, _) = self.state {
                socket.close(ticket);
            }
            if let State::On(..) = self.state {
                news.push(News::Watch(false));
            }
            (self.state, self.pause) = (State::Off, FIRST);
            return news;
        }
        match self.state {
            State::Joining(ticket, since) if now.saturating_sub(since) >= ANSWER => {
                socket.close(ticket);
                self.lost(now, &mut news);
            }
            State::Wait(until) if now < until => {}
            State::Off | State::Wait(_) => match socket.open(&self.access.to) {
                Some(ticket) => self.state = State::Joining(ticket, now),
                None => self.lost(now, &mut news),
            },
            _ => {}
        }
        news
    }

    fn send(&mut self, socket: &mut dyn Socket, message: &[u8]) -> bool {
        // a socket gone without a word is found out here and reported as its close
        matches!(self.state, State::On(ticket, _) if socket.binary(ticket, message) == Sent::Yes)
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c < ' ' => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

/// `connected` of a `device` text; None for any other text, which is nothing to the mod.
fn device(text: &str) -> Option<bool> {
    let fields = text.trim().strip_prefix('{')?.strip_suffix('}')?;
    let field = |name: &str| fields.split(',').filter_map(|f| f.split_once(':')).find(|(k, _)| k.trim().trim_matches('"') == name).map(|(_, v)| v.trim());
    match (field("type")?, field("connected")?) {
        (r#""device""#, "true") => Some(true),
        (r#""device""#, "false") => Some(false),
        _ => None,
    }
}
