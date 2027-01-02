//! Which addresses are taken, and the socket to a relay on this PC over a real port of 127.0.0.1.
use std::net::{SocketAddrV4, TcpListener, TcpStream};
use std::thread::{JoinHandle, spawn};
use std::time::{Duration, Instant};
use std::io::{Read, Write};
use tungstenite::protocol::CloseFrame;
use tungstenite::{Message, WebSocket};
use watch_host::local::{LocalSocket, QUEUE};
use watch_host::route::{Access, Dial, Event, Relay, Sent, Socket};
use watch_host::wire;

fn access(url: &str) -> Result<Relay, &'static str> {
    Access::parse(&format!("url={url}\nkey=k\n")).map(Relay::new)
}

#[test]
fn only_this_pc_is_taken_without_encryption() {
    for url in ["ws://127.0.0.1:8080", "ws://127.0.0.1:8080/", "ws://127.0.0.1:8080/game", "ws://127.0.0.1:65535/a/b?c=d"] {
        assert!(access(url).is_ok_and(|r| r.local()), "{url}");
    }
    assert!(access("wss://example.invalid/game").is_ok_and(|r| !r.local()));
    for url in [
        "ws://localhost:8080/game",
        "ws://127.0.0.2:8080",
        "ws://127.1.2.3:8080",
        "ws://127.1:8080",
        "ws://2130706433:8080",
        "ws://0.0.0.0:8080",
        "ws://[::1]:8080",
        "ws://127.0.0.1@example.invalid:8080",
        "ws://127.0.0.1:8080@example.invalid:80",
        "ws://user@127.0.0.1:8080",
        "ws://127.0.0.1.example:8080",
        "ws://127.0.0.1.example.invalid/game",
        "ws://127.0.0.10:8080",
        "ws://127.0.0.1",
        "ws://127.0.0.1/game",
        "ws://127.0.0.1:/game",
        "ws://127.0.0.1:0/game",
        "ws://127.0.0.1:65536",
        "ws://127.0.0.1:80a/game",
        "ws://127.0.0.1:8080?x",
        "ws://127.0.0.1:8080/a b",
        "ws://127.0.0.1:8080/#x",
        "ws://192.168.0.2:8080",
        "ws://example.invalid/game",
        "WS://127.0.0.1:8080",
        "http://127.0.0.1:8080",
        "127.0.0.1:8080",
    ] {
        assert_eq!(access(url).err(), Some("the url is neither wss:// nor ws://127.0.0.1:port"), "{url}");
    }
}

fn listen() -> (TcpListener, Dial) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address: SocketAddrV4 = listener.local_addr().unwrap().to_string().parse().unwrap();
    (listener, Dial::Local { address, path: "/game".into() })
}

/// The relay's side of one connection, played by `then`.
fn serve<R: Send + 'static>(listener: TcpListener, then: impl FnOnce(WebSocket<TcpStream>) -> R + Send + 'static) -> JoinHandle<R> {
    spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        #[allow(clippy::result_large_err)]
        let socket = tungstenite::accept_hdr(stream, |request: &tungstenite::handshake::server::Request, response| {
            assert_eq!(request.uri().path(), "/game");
            Ok(response)
        });
        then(socket.unwrap())
    })
}

/// Events until `last`, at most 10 s.
fn until(socket: &mut LocalSocket, ticket: u64, last: impl Fn(&Event) -> bool) -> Vec<Event> {
    let (end, mut seen) = (Instant::now() + Duration::from_secs(10), Vec::new());
    loop {
        for (from, event) in socket.events() {
            assert_eq!(from, ticket);
            seen.push(event);
        }
        if seen.last().is_some_and(&last) {
            return seen;
        }
        assert!(Instant::now() < end, "{seen:?}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// For a relay that says nothing first: else more than `Open` may be there at once.
fn open(socket: &mut LocalSocket, to: &Dial) -> u64 {
    let ticket = socket.open(to).unwrap();
    assert_eq!(until(socket, ticket, |e| *e == Event::Open), [Event::Open]);
    ticket
}

fn closed(event: &Event) -> bool {
    matches!(event, Event::Closed(_))
}

#[test]
fn messages_go_both_ways_and_our_close_reaches_the_relay() {
    let (listener, to) = listen();
    let relay = serve(listener, |mut s| {
        let auth = s.read().unwrap();
        s.send(Message::text("hello")).unwrap();
        s.send(Message::binary(vec![7; wire::MAX])).unwrap();
        let big = s.read().unwrap();
        let Message::Close(Some(frame)) = s.read().unwrap() else { panic!("no close") };
        (auth, big, u16::from(frame.code))
    });
    let mut socket = LocalSocket::default();
    let ticket = open(&mut socket, &to);
    assert_eq!(socket.text(ticket, "auth"), Sent::Yes);
    let got = until(&mut socket, ticket, |e| matches!(e, Event::Binary(_)));
    assert_eq!(got, [Event::Text("hello".into()), Event::Binary(vec![7; wire::MAX])]);
    assert_eq!(socket.binary(ticket, &vec![9; wire::MAX]), Sent::Yes);
    socket.close(ticket);
    assert_eq!(socket.binary(ticket, &[1]), Sent::Gone);
    let (auth, big, code) = relay.join().unwrap();
    assert_eq!((auth, big, code), (Message::text("auth"), Message::binary(vec![9; wire::MAX]), 1000));
}

#[test]
fn close_codes_are_handed_on_and_a_dead_relay_is_a_lost_connection() {
    for (code, expected) in [(Some(4000), 4000), (Some(4003), 4003), (Some(1001), 1001), (None, 1006)] {
        let (listener, to) = listen();
        let relay = serve(listener, move |mut s| {
            // without a code: the stream just ends, as a killed relay's
            if let Some(code) = code {
                s.close(Some(CloseFrame { code: code.into(), reason: "".into() })).unwrap();
                while s.read().is_ok() {}
            }
        });
        let mut socket = LocalSocket::default();
        // the two may come in one batch
        let ticket = socket.open(&to).unwrap();
        assert_eq!(until(&mut socket, ticket, closed), [Event::Open, Event::Closed(Some(expected))]);
        relay.join().unwrap();
    }
}

#[test]
fn a_message_over_the_limit_is_refused_both_ways() {
    let (listener, to) = listen();
    let relay = serve(listener, |mut s| {
        s.send(Message::binary(vec![0; wire::MAX + 1])).unwrap();
        let Ok(Message::Close(Some(frame))) = s.read() else { return 0 };
        u16::from(frame.code)
    });
    let mut socket = LocalSocket::default();
    let ticket = socket.open(&to).unwrap();
    assert_eq!(until(&mut socket, ticket, closed), [Event::Open, Event::Closed(Some(1009))]);
    assert_eq!(relay.join().unwrap(), 1009);

    let (listener, to) = listen();
    // nothing of the large one arrives
    let relay = serve(listener, |mut s| s.read().map(|m| matches!(m, Message::Close(_))));
    let ticket = open(&mut socket, &to);
    assert_eq!(socket.binary(ticket, &vec![0; wire::MAX + 1]), Sent::Gone);
    assert_eq!(socket.events(), [(ticket, Event::Closed(Some(1009)))]);
    assert!(relay.join().unwrap().unwrap());
}

#[test]
fn a_full_queue_is_busy() {
    // accepted late: the thread is still in the handshake, nothing leaves the queue
    let (listener, to) = listen();
    let mut socket = LocalSocket::default();
    let ticket = socket.open(&to).unwrap();
    for _ in 0..QUEUE {
        assert_eq!(socket.binary(ticket, &[1]), Sent::Yes);
    }
    assert_eq!(socket.binary(ticket, &[1]), Sent::Busy);
    let relay = serve(listener, |mut s| (0..QUEUE).filter(|_| s.read().is_ok_and(|m| m.is_binary())).count());
    assert_eq!(relay.join().unwrap(), QUEUE);
}

#[test]
fn no_relay_and_a_redirect_never_come_up() {
    let (listener, to) = listen();
    drop(listener);
    let mut socket = LocalSocket::default();
    let ticket = socket.open(&to).unwrap();
    assert_eq!(until(&mut socket, ticket, closed), [Event::Closed(None)]);

    let (listener, to) = listen();
    let other = TcpListener::bind("127.0.0.1:0").unwrap();
    other.set_nonblocking(true).unwrap();
    let location = other.local_addr().unwrap();
    let relay = spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let _ = stream.read(&mut [0; 2048]).unwrap();
        write!(stream, "HTTP/1.1 302 Found\r\nLocation: ws://{location}/game\r\nContent-Length: 0\r\n\r\n").unwrap();
        stream
    });
    let ticket = socket.open(&to).unwrap();
    assert_eq!(until(&mut socket, ticket, closed), [Event::Closed(None)]);
    relay.join().unwrap();
    assert!(other.accept().is_err(), "the redirect was followed");
    // a url of the game's socket is not ours
    assert_eq!(socket.open(&Dial::Game("wss://example.invalid".into())), None);
}
