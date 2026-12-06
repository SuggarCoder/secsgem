//! Port of test_connection.py and test_hsms_connections.py.
//!
//! test_connection.py only contains a mock connection/server used by other Python tests, so these
//! are loopback tests of the real `TcpConnection` (client and server) and of the HSMS protocol
//! running on top of it.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use secsgem::common::{Connection, Protocol, TcpConnection, TcpEndpoint, TcpMode};
use secsgem::hsms::{ConnectionState, HsmsConnectMode, HsmsProtocol, HsmsSettings};

const TIMEOUT: Duration = Duration::from_secs(5);

/// Get a currently unused local port.
fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Wait until a condition is met.
fn wait_until(condition: impl Fn() -> bool) -> bool {
    let deadline = Instant::now() + TIMEOUT;
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    condition()
}

/// Records the events of a connection.
#[derive(Default)]
struct Recorder {
    connected: AtomicUsize,
    disconnecting: AtomicUsize,
    disconnected: AtomicUsize,
    data: Mutex<Vec<u8>>,
}

impl Recorder {
    fn attach(connection: &dyn Connection) -> Arc<Self> {
        let recorder = Arc::new(Self::default());
        let events = connection.events();

        let r = recorder.clone();
        events.connected.register(move |_| {
            r.connected.fetch_add(1, Ordering::SeqCst);
        });
        let r = recorder.clone();
        events.disconnecting.register(move |_| {
            r.disconnecting.fetch_add(1, Ordering::SeqCst);
        });
        let r = recorder.clone();
        events.disconnected.register(move |_| {
            r.disconnected.fetch_add(1, Ordering::SeqCst);
        });
        let r = recorder.clone();
        events
            .data
            .register(move |data| r.data.lock().unwrap().extend_from_slice(data));

        recorder
    }

    fn connected(&self) -> usize {
        self.connected.load(Ordering::SeqCst)
    }

    fn disconnected(&self) -> usize {
        self.disconnected.load(Ordering::SeqCst)
    }

    fn wait_data(&self, expected: &[u8]) -> bool {
        wait_until(|| self.data.lock().unwrap().as_slice() == expected)
    }
}

fn endpoint(port: u16, description: &str) -> TcpEndpoint {
    TcpEndpoint::new("127.0.0.1", port, 1.0, description)
}

/// Create an enabled server and client on a fresh port, wait for the connection.
fn connected_pair() -> (TcpConnection, Arc<Recorder>, TcpConnection, Arc<Recorder>) {
    let port = free_port();

    let server = TcpConnection::server(endpoint(port, "server"));
    let server_recorder = Recorder::attach(&server);
    server.enable();

    let client = TcpConnection::client(endpoint(port, "client"));
    let client_recorder = Recorder::attach(&client);
    client.enable();

    assert!(
        wait_until(|| server.connected() && client.connected()),
        "connection not established"
    );
    assert!(wait_until(
        || server_recorder.connected() == 1 && client_recorder.connected() == 1
    ));

    (server, server_recorder, client, client_recorder)
}

#[test]
fn tcp_connection_modes_and_display() {
    let client = TcpConnection::new(TcpMode::Client, endpoint(1234, "HSMS Active"));
    let server = TcpConnection::new(TcpMode::Server, endpoint(1234, "HSMS Passive"));

    assert_eq!(client.mode(), TcpMode::Client);
    assert_eq!(server.mode(), TcpMode::Server);
    assert_eq!(
        client.to_string(),
        "HSMS Active connection to 127.0.0.1:1234"
    );
    assert_eq!(
        server.to_string(),
        "HSMS Passive connection to 127.0.0.1:1234"
    );
    assert!(!client.connected());
    assert!(!client.disconnecting());
}

#[test]
fn tcp_send_without_connection_fails() {
    let client = TcpConnection::client(endpoint(free_port(), "client"));

    assert!(!client.send_data(b"test"));

    // disabling a connection that was never enabled is a no-op
    client.disable();
}

#[test]
fn tcp_client_server_connect() {
    let (server, _server_recorder, client, _client_recorder) = connected_pair();

    client.disable();
    server.disable();
}

#[test]
fn tcp_client_server_data() {
    let (server, server_recorder, client, client_recorder) = connected_pair();

    assert!(client.send_data(b"hello server"));
    assert!(server_recorder.wait_data(b"hello server"));

    assert!(server.send_data(b"hello client"));
    assert!(client_recorder.wait_data(b"hello client"));

    // larger payload, received in multiple chunks
    let payload: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
    client_recorder.data.lock().unwrap().clear();
    assert!(server.send_data(&payload));
    assert!(client_recorder.wait_data(&payload));

    client.disable();
    server.disable();
}

#[test]
fn tcp_client_disable_disconnects_server() {
    let (server, server_recorder, client, client_recorder) = connected_pair();

    client.disable();

    assert!(!client.connected());
    assert_eq!(client_recorder.disconnecting.load(Ordering::SeqCst), 1);
    assert_eq!(client_recorder.disconnected(), 1);

    assert!(wait_until(|| server_recorder.disconnected() == 1));
    assert_eq!(server_recorder.disconnecting.load(Ordering::SeqCst), 1);
    assert!(!server.connected());
    assert!(!client.send_data(b"test"));

    server.disable();
}

#[test]
fn tcp_server_accepts_reconnect() {
    let (server, server_recorder, client, client_recorder) = connected_pair();

    client.disable();
    assert!(wait_until(|| server_recorder.disconnected() == 1));

    // the server is still enabled and waits for the next connection
    client.enable();
    assert!(wait_until(
        || server_recorder.connected() == 2 && client_recorder.connected() == 2
    ));
    assert!(wait_until(|| server.connected() && client.connected()));

    assert!(client.send_data(b"again"));
    assert!(server_recorder.wait_data(b"again"));

    client.disable();
    server.disable();
}

#[test]
fn tcp_server_disable_disconnects_client() {
    let (server, server_recorder, client, client_recorder) = connected_pair();

    server.disable();

    assert!(!server.connected());
    assert_eq!(server_recorder.disconnected(), 1);

    assert!(wait_until(|| client_recorder.disconnected() == 1));
    assert!(!client.connected());

    client.disable();
}

#[test]
fn tcp_client_with_raw_server() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let client = TcpConnection::client(endpoint(port, "client"));
    let recorder = Recorder::attach(&client);
    client.enable();

    let (mut peer, _) = listener.accept().unwrap();
    peer.set_read_timeout(Some(TIMEOUT)).unwrap();

    assert!(wait_until(
        || client.connected() && recorder.connected() == 1
    ));

    assert!(client.send_data(b"\x00\x01\x02\x03"));
    let mut buffer = [0u8; 4];
    peer.read_exact(&mut buffer).unwrap();
    assert_eq!(&buffer, b"\x00\x01\x02\x03");

    peer.write_all(b"response").unwrap();
    assert!(recorder.wait_data(b"response"));

    // remote closes the connection
    drop(peer);
    assert!(wait_until(|| recorder.disconnected() == 1));
    assert!(!client.connected());

    client.disable();
}

#[test]
fn tcp_server_with_raw_client() {
    let port = free_port();

    let server = TcpConnection::server(endpoint(port, "server"));
    let recorder = Recorder::attach(&server);
    server.enable();

    // the server binds in a background thread, retry until it accepts
    let deadline = Instant::now() + TIMEOUT;
    let mut peer = loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(stream) => break stream,
            Err(err) => {
                assert!(Instant::now() < deadline, "server not reachable: {err}");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    peer.set_read_timeout(Some(TIMEOUT)).unwrap();

    assert!(wait_until(
        || server.connected() && recorder.connected() == 1
    ));

    peer.write_all(b"request").unwrap();
    assert!(recorder.wait_data(b"request"));

    assert!(server.send_data(b"reply"));
    let mut buffer = [0u8; 5];
    peer.read_exact(&mut buffer).unwrap();
    assert_eq!(&buffer, b"reply");

    // remote closes the connection
    drop(peer);
    assert!(wait_until(|| recorder.disconnected() == 1));
    assert!(!server.connected());

    server.disable();
}

// ---------------------------------------------------------------------------------------------
// HSMS protocol over TCP loopback
// ---------------------------------------------------------------------------------------------

fn hsms_protocol(port: u16, connect_mode: HsmsConnectMode) -> Arc<HsmsProtocol> {
    let settings = HsmsSettings::new()
        .with_address("127.0.0.1")
        .with_port(port)
        .with_connect_mode(connect_mode)
        .with_timeouts(secsgem::common::Timeouts::default().t5(1.0));
    Arc::new(settings).create_hsms_protocol()
}

#[test]
fn hsms_active_passive_over_tcp() {
    let port = free_port();

    let passive = hsms_protocol(port, HsmsConnectMode::Passive);
    let active = hsms_protocol(port, HsmsConnectMode::Active);

    // passive side answers S1F1 with S1F2
    let weak: Weak<HsmsProtocol> = Arc::downgrade(&passive);
    let requests = Arc::new(AtomicUsize::new(0));
    let counter = requests.clone();
    passive.events().register("message_received", move |data| {
        let Some(protocol) = weak.upgrade() else {
            return;
        };
        let message = data.message().expect("message");
        if message.header.stream() == 1 && message.header.function() == 1 {
            counter.fetch_add(1, Ordering::SeqCst);
            let s1f2 = protocol
                .settings()
                .streams_functions()
                .function(1, 2)
                .unwrap()
                .create_with(secsgem::vlist![])
                .unwrap();
            assert!(protocol.send_response(&s1f2, message.header.system()));
        }
    });

    let communicating = Arc::new(AtomicUsize::new(0));
    for protocol in [&passive, &active] {
        let c = communicating.clone();
        protocol.events().register("communicating", move |_| {
            c.fetch_add(1, Ordering::SeqCst);
        });
    }

    passive.enable();
    active.enable();

    assert!(
        wait_until(
            || active.connection_state().current() == ConnectionState::ConnectedSelected
                && passive.connection_state().current() == ConnectionState::ConnectedSelected
        ),
        "not selected: active {:?}, passive {:?}",
        active.connection_state().current(),
        passive.connection_state().current()
    );
    assert!(wait_until(|| communicating.load(Ordering::SeqCst) == 2));
    assert!(active.is_connected());
    assert!(passive.is_connected());

    // linktest in both directions
    assert!(active.send_linktest_req().is_some());
    assert!(passive.send_linktest_req().is_some());

    // data message
    let s1f1 = active
        .settings()
        .streams_functions()
        .function(1, 1)
        .unwrap()
        .create();
    let response = active
        .send_and_waitfor_response(&s1f1)
        .expect("S1F2 response");
    assert_eq!(response.header.stream(), 1);
    assert_eq!(response.header.function(), 2);
    assert_eq!(requests.load(Ordering::SeqCst), 1);

    // deselect
    assert!(active.send_deselect_req().is_some());
    assert!(wait_until(|| active.connection_state().current()
        == ConnectionState::ConnectedNotSelected
        && passive.connection_state().current()
            == ConnectionState::ConnectedNotSelected));

    // separate by disabling the active side
    active.disable();
    assert!(!active.is_connected());
    assert_eq!(
        active.connection_state().current(),
        ConnectionState::NotConnected
    );
    assert!(wait_until(|| !passive.is_connected()
        && passive.connection_state().current()
            == ConnectionState::NotConnected));

    passive.disable();
}

#[test]
fn hsms_reconnect_over_tcp() {
    let port = free_port();

    let passive = hsms_protocol(port, HsmsConnectMode::Passive);
    let active = hsms_protocol(port, HsmsConnectMode::Active);

    passive.enable();
    active.enable();

    let selected =
        |p: &HsmsProtocol| p.connection_state().current() == ConnectionState::ConnectedSelected;

    assert!(wait_until(|| selected(&active) && selected(&passive)));

    active.disable();
    assert!(wait_until(
        || passive.connection_state().current() == ConnectionState::NotConnected
    ));

    // passive side accepts a new connection
    active.enable();
    assert!(wait_until(|| selected(&active) && selected(&passive)));

    active.disable();
    passive.disable();
}
