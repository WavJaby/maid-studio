//! The W2e gate's stand-in relay on a real port of 127.0.0.1: WebSocket frames in and out of the same stand-in the W2b gate runs in the
//! game (src/standin.rs), which plays the backend and the watch and records. One connection at a time.
//! `relay PORT RECORDING CONTROL KEY [REFUSE]`: PORT 0 = any free one, told as `RELAY port=N`; lines appended to CONTROL are the
//! stand-in's commands; REFUSE = close code answering the sign-in.
use std::io::ErrorKind;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::time::{Duration, Instant};
use tungstenite::protocol::CloseFrame;
use tungstenite::{Error, Message, WebSocket};
use watch_host::{route, wire};

macro_rules! say {
    ($($a:tt)*) => {{
        let _ = std::io::Write::write_fmt(&mut std::io::stdout(), format_args!("[watch] {}\n", format_args!($($a)*)));
    }};
}

#[path = "../../../src/standin.rs"]
#[allow(dead_code)]
mod standin;

use route::{Dial, Event, Socket};

/// The stand-in counts its lag in these, as client ticks.
const TICK: Duration = Duration::from_millis(50);
const IDLE: Duration = Duration::from_millis(5);

fn waits(e: &Error) -> bool {
    matches!(e, Error::Io(e) if e.kind() == ErrorKind::WouldBlock)
}

struct Peer {
    socket: WebSocket<TcpStream>,
    ticket: u64,
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [port, recording, control, key] = [0, 1, 2, 3].map(|i| args.get(i).expect("relay PORT RECORDING CONTROL KEY [REFUSE]").clone());
    let refuse = args.get(4).and_then(|c| c.parse().ok());
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port.parse::<u16>().expect("port"))).expect("bind 127.0.0.1");
    listener.set_nonblocking(true).expect("nonblocking");
    let mut watch = standin::Standin::new(&recording, refuse, &key, None).expect("recording");
    say!("RELAY port={}", listener.local_addr().expect("address").port());
    let (mut peer, mut read, mut ticked): (Option<Peer>, usize, Instant) = (None, 0, Instant::now());
    loop {
        if peer.is_none()
            && let Ok((stream, from)) = listener.accept()
        {
            peer = accept(stream).map(|(socket, path)| {
                say!("RELAY connection from_loopback={} path={path}", from.ip().is_loopback());
                let to = Dial::Local { address: std::net::SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0), path };
                Peer { socket, ticket: watch.open(&to).unwrap_or_default() }
            });
        }
        if let Some(p) = &mut peer {
            let gone = match p.socket.read() {
                Ok(Message::Text(text)) => {
                    watch.text(p.ticket, &text);
                    None
                }
                Ok(Message::Binary(data)) => {
                    watch.binary(p.ticket, &data);
                    None
                }
                Ok(Message::Close(frame)) => Some(format!("closed code={}", frame.map_or(1005, |f| f.code.into()))),
                Ok(_) => None,
                Err(e) if waits(&e) => None,
                Err(_) => Some("lost".into()),
            };
            if let Some(how) = gone {
                say!("RELAY peer {how}");
                let _ = p.socket.flush();
                watch.close(p.ticket);
                peer = None;
            }
        }
        if ticked.elapsed() >= TICK {
            ticked = Instant::now();
            for (_, event) in watch.events() {
                let Some(p) = &mut peer else { continue };
                let sent = match event {
                    Event::Text(text) => p.socket.write(Message::text(text)),
                    Event::Binary(data) => p.socket.write(Message::binary(data)),
                    Event::Closed(code) => p.socket.close(code.map(|c| CloseFrame { code: c.into(), reason: "".into() })),
                    Event::Open => Ok(()),
                };
                if let Err(e) = sent.and_then(|()| p.socket.flush())
                    && !waits(&e)
                {
                    say!("RELAY send: {e}");
                }
            }
        }
        if let Some(p) = &mut peer {
            let _ = p.socket.flush();
        }
        // the new whole lines of the control file
        if let Ok(text) = std::fs::read_to_string(&control)
            && let Some(end) = text.get(read..).and_then(|t| t.rfind('\n'))
        {
            for line in text[read..read + end].lines() {
                say!("command {line}");
                watch.command(line.trim_end());
            }
            read += end + 1;
        }
        std::thread::sleep(IDLE);
    }
}

fn accept(stream: TcpStream) -> Option<(WebSocket<TcpStream>, String)> {
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut path = String::new();
    // the error type is the handshake's: nothing to do with it here
    #[allow(clippy::result_large_err)]
    let socket = tungstenite::accept_hdr(stream, |request: &tungstenite::handshake::server::Request, response| {
        path = request.uri().path().to_owned();
        Ok(response)
    })
    .ok()?;
    socket.get_ref().set_nonblocking(true).ok()?;
    Some((socket, path))
}
