//! The socket to a relay on this PC (the game's own refuses local addresses). One thread a connection; the game's tick only hands over and takes.
//! No TLS, no redirect, no proxy, no name lookup: it dials the parsed 127.0.0.1 address and nothing else. Logs nothing: the key passes here.
use crate::route::{Dial, Event, Sent, Socket};
use crate::wire;
use std::io::ErrorKind;
use std::net::{SocketAddr, SocketAddrV4, TcpStream};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tungstenite::{Error, Message, WebSocket};

/// Messages waiting for the thread; one more is `Busy`.
pub const QUEUE: usize = 8;
/// Connecting and the handshake, each: as long as the game's own socket waits.
const CONNECT: Duration = Duration::from_secs(10);
/// Between two looks at the socket and the queue with nothing to do.
const IDLE: Duration = Duration::from_millis(5);
/// How long our close waits for the relay's.
const FAREWELL: Duration = Duration::from_secs(1);
const TOO_BIG: u16 = 1009;
const NO_CODE: u16 = 1005;
const LOST: u16 = 1006;

type Events = Arc<Mutex<Vec<(u64, Event)>>>;

/// At most one connection: `open` ends the one before.
#[derive(Default)]
pub struct LocalSocket {
    ticket: u64,
    /// Dropping it closes the connection.
    out: Option<SyncSender<Message>>,
    events: Events,
}

fn lock(events: &Events) -> MutexGuard<'_, Vec<(u64, Event)>> {
    events.lock().unwrap_or_else(|e| e.into_inner())
}

impl LocalSocket {
    fn say(&mut self, ticket: u64, message: Message) -> Sent {
        let Some(out) = self.out.as_ref().filter(|_| ticket == self.ticket) else { return Sent::Gone };
        if message.len() > wire::MAX {
            self.out = None;
            lock(&self.events).push((ticket, Event::Closed(Some(TOO_BIG))));
            return Sent::Gone;
        }
        match out.try_send(message) {
            Ok(()) => Sent::Yes,
            Err(TrySendError::Full(_)) => Sent::Busy,
            // the thread has ended and said why
            Err(TrySendError::Disconnected(_)) => Sent::Gone,
        }
    }
}

impl Socket for LocalSocket {
    fn open(&mut self, to: &Dial) -> Option<u64> {
        let Dial::Local { address, path } = to else { return None };
        self.ticket += 1;
        let (out, queue) = sync_channel(QUEUE);
        self.out = Some(out);
        let (address, path, ticket, events) = (*address, path.clone(), self.ticket, self.events.clone());
        let tell = move |event| lock(&events).push((ticket, event));
        std::thread::Builder::new().name("watch-link".into()).spawn(move || run(address, &path, &queue, &tell)).ok()?;
        Some(ticket)
    }
    fn text(&mut self, ticket: u64, text: &str) -> Sent {
        self.say(ticket, Message::text(text))
    }
    fn binary(&mut self, ticket: u64, data: &[u8]) -> Sent {
        self.say(ticket, Message::binary(data.to_vec()))
    }
    fn close(&mut self, ticket: u64) {
        if ticket == self.ticket {
            self.out = None;
        }
    }
    fn events(&mut self) -> Vec<(u64, Event)> {
        std::mem::take(&mut *lock(&self.events))
    }
}

fn connect(address: SocketAddrV4, path: &str) -> Option<WebSocket<TcpStream>> {
    let stream = TcpStream::connect_timeout(&SocketAddr::V4(address), CONNECT).ok()?;
    stream.set_nodelay(true).ok()?;
    stream.set_read_timeout(Some(CONNECT)).ok()?;
    stream.set_write_timeout(Some(CONNECT)).ok()?;
    let config = WebSocketConfig::default().max_message_size(Some(wire::MAX)).max_frame_size(Some(wire::MAX));
    let url = format!("ws://{address}{}", if path.is_empty() { "/" } else { path });
    // the client handshake over our own stream: any answer but 101 is a failure
    let (socket, _) = tungstenite::client::client_with_config(url, stream, Some(config)).ok()?;
    socket.get_ref().set_nonblocking(true).ok()?;
    Some(socket)
}

fn waits(e: &Error) -> bool {
    matches!(e, Error::Io(e) if e.kind() == ErrorKind::WouldBlock)
}

/// Our close: said, then read until the relay's comes back, so that it is not lost with the stream.
fn farewell(mut socket: WebSocket<TcpStream>, code: CloseCode) {
    let stream = socket.get_ref();
    if stream.set_nonblocking(false).and_then(|()| stream.set_read_timeout(Some(FAREWELL))).is_err() {
        return;
    }
    if socket.close(Some(CloseFrame { code, reason: "".into() })).is_ok() {
        while socket.read().is_ok() {}
    }
}

fn run(address: SocketAddrV4, path: &str, queue: &Receiver<Message>, tell: &impl Fn(Event)) {
    let Some(mut socket) = connect(address, path) else { return tell(Event::Closed(None)) };
    tell(Event::Open);
    // the next message is taken only once the last one left whole, so the queue is the bound
    let mut flushed = true;
    loop {
        let mut idle = true;
        if flushed {
            match queue.try_recv() {
                Ok(message) => match socket.write(message) {
                    Ok(()) => (flushed, idle) = (false, false),
                    Err(e) if waits(&e) => flushed = false,
                    Err(_) => return tell(Event::Closed(Some(LOST))),
                },
                Err(TryRecvError::Disconnected) => return farewell(socket, CloseCode::Normal),
                Err(TryRecvError::Empty) => {}
            }
        }
        // also the replies the library owes: pong, close
        match socket.flush() {
            Ok(()) => flushed = true,
            Err(e) if waits(&e) => {}
            Err(_) => return tell(Event::Closed(Some(LOST))),
        }
        match socket.read() {
            Ok(Message::Text(text)) => {
                idle = false;
                tell(Event::Text(text.as_str().to_owned()));
            }
            Ok(Message::Binary(data)) => {
                idle = false;
                tell(Event::Binary(data.to_vec()));
            }
            Ok(Message::Close(frame)) => {
                tell(Event::Closed(Some(frame.map_or(NO_CODE, |f| f.code.into()))));
                let _ = socket.flush();
                return;
            }
            Ok(_) => idle = false,
            Err(e) if waits(&e) => {}
            Err(Error::Capacity(_)) => {
                tell(Event::Closed(Some(TOO_BIG)));
                return farewell(socket, CloseCode::Size);
            }
            Err(_) => return tell(Event::Closed(Some(LOST))),
        }
        if idle {
            std::thread::sleep(IDLE);
        }
    }
}
