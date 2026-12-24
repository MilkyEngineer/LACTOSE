//! The loop, over a half of the tests' own: `ServerNetwork` and `ClientNetwork` are other
//! lanes' and the trait is sealed, so what stands here is shaped as they are, a mailbox
//! behind a mutex and a transport of this crate under it. `README.md`, "Proof", says which
//! of these lane `net-pack` repeats over the real halves.

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::AtomicU64;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use lactose_net_host::Handshake;
use lactose_net_host::transport::{ConnectionId, DisconnectReason, PlayerKey, TransportEvent};
use lactose_net_host::wire::{CLOSE_REPEATS, MAX_DATAGRAMS_PER_POLL};
use lactose_task::StdPlatform;

use super::*;
use crate::random::{SeededEntropy, player_key};
use crate::transport::{
    LoopbackClient, LoopbackConfig, LoopbackServer, UdpClient, UdpServer, UdpServerConfig,
};

const REASON: &[u8] = b"why it ended";

/// What the test hands the half, as a session half does.
enum Told {
    Send(Vec<u8>),
    /// Send the reason to every connection, close each, and be closed.
    Leave,
}

/// What the test does inside a pump, after it took its mailbox.
type Inside = Box<dyn FnMut(u64) + Send>;

struct Half<T> {
    transport: T,
    mailbox: Arc<Mutex<Vec<Told>>>,
    connections: Vec<ConnectionId>,
    pumps: u64,
    closed: bool,
    inside: Inside,
    /// How long after its `now` a pump says it next has something due.
    next_due: Duration,
    waits: Arc<Mutex<Vec<Duration>>>,
    /// The transport's own count of what the flood sent it, and the most one pump read.
    flood: fn(&T) -> u64,
    most: Arc<AtomicU64>,
    dropped: Option<Sender<Option<String>>>,
}

impl<T: Transport + Wait> Half<T> {
    fn new(transport: T) -> Self {
        Self {
            transport,
            mailbox: Arc::default(),
            connections: Vec::new(),
            pumps: 0,
            closed: false,
            inside: Box::new(|_| {}),
            next_due: Duration::from_secs(3600),
            waits: Arc::default(),
            flood: |_| 0,
            most: Arc::default(),
            dropped: None,
        }
    }
}

impl<T: Transport + Wait> sealed::Sealed for Half<T> {
    fn pump(&mut self, now: Instant) -> Instant {
        self.pumps += 1;
        let mut events = Vec::new();
        let before = (self.flood)(&self.transport);
        self.transport.poll(now, &mut events);
        self.most.fetch_max((self.flood)(&self.transport) - before, Ordering::Relaxed);
        for event in events {
            match event {
                TransportEvent::Connected(connection) => self.connections.push(connection),
                TransportEvent::Disconnected { connection, .. } => {
                    self.connections.retain(|&open| open != connection);
                }
                TransportEvent::Received(_) => {}
            }
        }
        let told = std::mem::take(&mut *self.mailbox.lock().unwrap());
        (self.inside)(self.pumps);
        for told in told {
            match told {
                Told::Send(payload) => {
                    for &connection in &self.connections {
                        self.transport.send(connection, &payload).unwrap();
                    }
                }
                Told::Leave => {
                    for connection in std::mem::take(&mut self.connections) {
                        for _ in 0..CLOSE_REPEATS {
                            self.transport.send(connection, REASON).unwrap();
                        }
                        self.transport.disconnect(connection);
                    }
                    self.closed = true;
                }
            }
        }
        now + self.next_due
    }

    fn wait(&mut self, at_most: Duration) {
        self.waits.lock().unwrap().push(at_most);
        self.transport.wait(at_most);
    }

    fn closed(&self) -> bool {
        self.closed
    }
}

impl<T: Transport + Wait> NetworkHalf for Half<T> {}

impl<T> Drop for Half<T> {
    fn drop(&mut self) {
        if let Some(dropped) = &self.dropped {
            let _ = dropped.send(thread::current().name().map(str::to_owned));
        }
    }
}

const HANDSHAKE: Handshake = Handshake {
    protocol: lactose_net_host::handshake::ProtocolHash(1),
    build: lactose_net_host::handshake::BoundaryBuildId(2),
    cooked: lactose_net_host::handshake::CookedDataHash(3),
};

fn key(seed: u64) -> PlayerKey {
    player_key(&mut SeededEntropy::new(seed)).unwrap()
}

/// A server's end and a client's of it, connected.
fn loopback() -> (Half<LoopbackServer>, LoopbackClient) {
    let config = LoopbackConfig { handshake: HANDSHAKE, connections: 4 };
    let (server, dialer) = LoopbackServer::new(config);
    let client = dialer.dial(HANDSHAKE, &key(1).0).unwrap();
    connected(Half::new(server), client)
}

fn udp() -> (Half<UdpServer>, UdpClient) {
    let any: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let config = UdpServerConfig { handshake: HANDSHAKE, connections: 4, per_address: 4 };
    let server = UdpServer::bind(any, config, Box::new(SeededEntropy::new(2))).unwrap();
    let entropy = Box::new(SeededEntropy::new(3));
    let client = UdpClient::dial(server.local_address(), HANDSHAKE, &key(1).0, entropy).unwrap();
    connected(Half::new(server), client)
}

fn connected<S, C>(mut server: Half<S>, mut client: C) -> (Half<S>, C)
where
    S: Transport + Wait,
    C: Transport,
{
    let mut events = Vec::new();
    while events.is_empty() || server.connections.is_empty() {
        sealed::Sealed::pump(&mut server, Instant::now());
        client.poll(Instant::now(), &mut events);
        thread::yield_now();
    }
    assert!(matches!(events[..], [TransportEvent::Connected(_)]), "{events:?}");
    (server, client)
}

/// Polls `client` until its connection ends, and gives what it heard before that and why it
/// ended.
fn hear(client: &mut impl Transport) -> (Vec<Vec<u8>>, DisconnectReason) {
    let mut heard = Vec::new();
    loop {
        let mut events = Vec::new();
        client.poll(Instant::now(), &mut events);
        for event in events {
            match event {
                TransportEvent::Received(datagram) => heard.push(datagram.into_payload()),
                TransportEvent::Disconnected { reason, .. } => return (heard, reason),
                TransportEvent::Connected(_) => unreachable!("connected before"),
            }
        }
        thread::sleep(Duration::from_micros(200));
    }
}

/// Holds the `pump`th pump open after it took its mailbox: the first channel says that it
/// is, and the pump goes on once the second is sent to.
fn held_open(pump: u64) -> (Inside, Receiver<()>, Sender<()>) {
    let (is_open, open) = channel();
    let (release, released) = channel::<()>();
    let inside: Inside = Box::new(move |count| {
        if count == pump {
            is_open.send(()).unwrap();
            released.recv().unwrap();
        }
    });
    (inside, open, release)
}

/// The next pump after the one that is held takes the reason, whichever of the two the
/// flag was set in: what was handed over before `stop` is sent before the thread ends.
fn a_reason_handed_to_a_held_pump_is_heard<S, C>((mut half, mut client): (Half<S>, C))
where
    S: Transport + Wait,
    C: Transport,
{
    let mailbox = Arc::clone(&half.mailbox);
    let held = half.pumps + 1;
    let (inside, open, release) = held_open(held);
    half.inside = inside;
    let thread = NetworkThread::spawn(&StdPlatform, "network", half).unwrap();
    open.recv().unwrap();
    mailbox.lock().unwrap().push(Told::Leave);
    let shared = Arc::clone(&thread.shared);
    let stopping = thread::spawn(move || thread.stop());
    while !shared.stop.load(Ordering::Acquire) {
        thread::yield_now();
    }
    release.send(()).unwrap();
    let half = stopping.join().unwrap().expect("the thread hands the half back");
    assert_eq!(half.pumps, held + 1, "the pump that was held and one more");
    assert_eq!(hear(&mut client), (vec![REASON.to_vec(); CLOSE_REPEATS], DisconnectReason::Remote));
}

#[test]
fn a_leave_and_a_stop_against_a_held_pump_send_the_reason() {
    a_reason_handed_to_a_held_pump_is_heard(loopback());
}

#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_leave_and_a_stop_against_a_held_pump_send_the_reason_over_udp() {
    a_reason_handed_to_a_held_pump_is_heard(udp());
}

/// The handle dropped while a pump runs: the drop does not wait for it, the reason handed
/// over before is sent, and the half is dropped on its thread.
#[test]
fn a_handle_dropped_against_a_running_pump_ends_the_thread_behind_the_reason() {
    let (mut half, mut client) = loopback();
    let mailbox = Arc::clone(&half.mailbox);
    let (inside, open, release) = held_open(half.pumps + 1);
    half.inside = inside;
    let (dropped, was_dropped) = channel();
    half.dropped = Some(dropped);
    let thread = NetworkThread::spawn(&StdPlatform, "network", half).unwrap();
    open.recv().unwrap();
    mailbox.lock().unwrap().push(Told::Leave);
    drop(thread);
    // The pump is still held: the drop returned without it.
    release.send(()).unwrap();
    assert_eq!(was_dropped.recv().unwrap().as_deref(), Some("network"));
    assert_eq!(hear(&mut client), (vec![REASON.to_vec(); CLOSE_REPEATS], DisconnectReason::Remote));
}

/// A handle dropped with nothing said: the thread still ends, and the peer hears of it as
/// the transport has it.
#[test]
fn a_handle_dropped_alone_ends_the_thread() {
    let (mut half, mut client) = loopback();
    let (dropped, was_dropped) = channel();
    half.dropped = Some(dropped);
    drop(NetworkThread::spawn(&StdPlatform, "network", half).unwrap());
    assert_eq!(was_dropped.recv().unwrap().as_deref(), Some("network"));
    assert_eq!(hear(&mut client), (Vec::new(), DisconnectReason::Remote));
}

/// A half that is over ends its thread with nobody asking, and is still there for `stop`,
/// or is dropped with the handle.
#[test]
fn a_half_that_closes_ends_its_thread() {
    for stop in [true, false] {
        let (mut half, mut client) = loopback();
        half.mailbox.lock().unwrap().push(Told::Leave);
        let (dropped, was_dropped) = channel();
        half.dropped = Some(dropped);
        let thread = NetworkThread::spawn(&StdPlatform, "network", half).unwrap();
        while matches!(*thread.shared.slot(), Slot::Running) {
            thread::yield_now();
        }
        assert_eq!(hear(&mut client).1, DisconnectReason::Remote);
        if stop {
            assert!(thread.stop().expect("the half").closed);
        } else {
            drop(thread);
        }
        assert_ne!(was_dropped.recv().unwrap().as_deref(), Some("network"));
    }
}

#[test]
fn a_panic_on_the_thread_gives_cancelled() {
    let (mut half, _client) = loopback();
    half.inside = Box::new(|_| panic!("the test's own"));
    let thread = NetworkThread::spawn(&StdPlatform, "network", half).unwrap();
    let error = thread.stop().map(|_| ()).expect_err("no half to hand back");
    assert_eq!(error.kind(), ErrorKind::Cancelled);
}

/// What the loop asks its transport to wait: never over `MAX_WAIT`, and never past the
/// instant the pump gave.
#[test]
fn a_wait_ends_at_what_is_due_or_at_the_longest() {
    for (next_due, longest) in [
        (Duration::from_secs(3600), MAX_WAIT),
        (Duration::from_micros(300), Duration::from_micros(300)),
        (Duration::ZERO, Duration::ZERO),
    ] {
        let (mut half, _client) = loopback();
        half.next_due = next_due;
        let waits = Arc::clone(&half.waits);
        let thread = NetworkThread::spawn(&StdPlatform, "network", half).unwrap();
        while waits.lock().unwrap().len() < 3 {
            thread::yield_now();
        }
        thread.stop().unwrap();
        let waits = waits.lock().unwrap();
        assert!(waits.iter().all(|&wait| wait <= longest), "{next_due:?}: {waits:?}");
        if next_due > MAX_WAIT {
            assert!(waits.iter().all(|&wait| wait == MAX_WAIT), "{waits:?}");
        }
    }
}

/// Two threads fill the server's socket for as long as the test runs. What is handed to
/// the half still leaves, the pumps go on, and `stop` returns: each pump lasts
/// long enough for the socket to hold more than a poll may read, and reads no more.
#[test]
#[cfg_attr(miri, ignore = "a socket")]
fn a_flooded_socket_holds_neither_a_pump_nor_a_stop() {
    let (mut half, mut client) = udp();
    let (address, mailbox) = (half.transport.local_address(), Arc::clone(&half.mailbox));
    half.flood = |server| server.counters().malformed;
    half.inside = Box::new(|_| thread::sleep(Duration::from_millis(2)));
    let most = Arc::clone(&half.most);
    let flooding = Arc::new(AtomicBool::new(true));
    let floods: Vec<_> = (0..2)
        .map(|_| {
            let flooding = Arc::clone(&flooding);
            thread::spawn(move || {
                let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
                while flooding.load(Ordering::Relaxed) {
                    // A full socket drops it, which is what a flood is.
                    let _ = socket.send_to(&[0xff; 64], address);
                }
            })
        })
        .collect();
    let thread = NetworkThread::spawn(&StdPlatform, "network", half).unwrap();
    let bound = MAX_DATAGRAMS_PER_POLL as u64;
    let (mut heard, mut said) = (Vec::new(), Vec::new());
    while said.len() < 20 || most.load(Ordering::Relaxed) < bound {
        // What the flood lets through keeps the server from timing the client out.
        client.send(ConnectionId(1), b"here").unwrap();
        said.push(said.len().to_le_bytes().to_vec());
        mailbox.lock().unwrap().push(Told::Send(said[said.len() - 1].clone()));
        while heard.len() < said.len() {
            let mut events = Vec::new();
            client.poll(Instant::now(), &mut events);
            heard.extend(events.into_iter().filter_map(|event| match event {
                TransportEvent::Received(datagram) => Some(datagram.into_payload()),
                _ => None,
            }));
            thread::yield_now();
        }
    }
    mailbox.lock().unwrap().push(Told::Leave);
    let half = thread.stop().expect("the flood does not hold the thread");
    flooding.store(false, Ordering::Relaxed);
    for flood in floods {
        flood.join().unwrap();
    }
    assert_eq!(half.most.load(Ordering::Relaxed), bound, "the most one pump read");
    assert_eq!(heard, said);
    assert_eq!(hear(&mut client), (vec![REASON.to_vec(); CLOSE_REPEATS], DisconnectReason::Remote));
}
