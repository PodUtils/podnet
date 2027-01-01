//! The end of the TCP flows of a guest: a guest that is gone, a client that
//! closed for good, a real half-close that stays, a change of the peer, and
//! the places at the limit. The limits are short; the clock of the stack is
//! the real one. The published ports are in `publish_tcp_tests`.

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use pod_netstack::{NetStack, StackConfig};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::alive::Limits;
use super::kit::*;
use super::wire;
use super::RouterGuest;
use crate::network::{BoxFuture, Connected, Dial, Failure, Target, Way};
use crate::router::{parse, Router};

/// Short limits. A loaded host can hold a test for a second.
pub(super) const SHORT: Limits = Limits {
    every: Duration::from_millis(200),
    gone: Duration::from_secs(3),
    linger: Duration::from_millis(500),
};
/// A time that is longer than each of the two.
const LONG: u64 = 7000;

/// A way whose far ends stay silent; the test holds them.
#[derive(Default)]
struct Silent {
    ends: std::sync::Mutex<Vec<tokio::io::DuplexStream>>,
}

impl Dial for Silent {
    fn label(&self) -> String {
        "silent".into()
    }

    fn dial<'a>(
        &'a self,
        _: &'a Target,
        _: tokio::time::Instant,
    ) -> BoxFuture<'a, Result<Connected, Failure>> {
        Box::pin(async move {
            let (near, far) = tokio::io::duplex(64 * 1024);
            self.ends.lock().unwrap().push(far);
            Ok(Connected::new(Box::new(near)))
        })
    }
}

pub(super) struct Bench {
    router: Router,
    far: Arc<Silent>,
    pub(super) dir: tempfile::TempDir,
    served: tokio::task::JoinHandle<anyhow::Result<()>>,
}

impl Drop for Bench {
    fn drop(&mut self) {
        self.served.abort();
    }
}

impl Bench {
    /// A router with one guest at the socket `g.sock`; `keys` are more keys of
    /// the guest.
    pub(super) fn new(keys: &str, limits: Option<Limits>) -> Bench {
        let far = Arc::new(Silent::default());
        let mut bench = Bench::over(keys, limits, far.clone());
        bench.far = far;
        bench
    }

    /// The same over the way `way`.
    pub(super) fn over(keys: &str, limits: Option<Limits>, way: Arc<dyn Dial>) -> Bench {
        let dir = tempfile::tempdir().unwrap();
        let text = format!(
            "networks:\n  a: direct\nguests:\n  - wire: unix:{}/g.sock\n    net: 10.66.0.0/24\n    via: a\n{keys}",
            dir.path().display()
        );
        let ways = [("a".to_string(), Way::destination(way))].into();
        let router = Router::build(&parse(&text).unwrap(), ways).unwrap();
        if let Some(limits) = limits {
            router.guests[0].alive.set(limits).unwrap();
        }
        let opened = router.guests[0].open(false).unwrap();
        let served = tokio::spawn(router.guests[0].clone().serve(opened));
        Bench {
            router,
            far: Arc::default(),
            dir,
            served,
        }
    }

    pub(super) fn guest(&self) -> &Arc<RouterGuest> {
        &self.router.guests[0]
    }

    /// Put `stack` on the wire: the tasks that move its packets.
    pub(super) fn attach(&self, stack: &NetStack) -> Wire {
        let fd = wire::connect_seqpacket(&self.dir.path().join("g.sock")).unwrap();
        Wire(join(stack, fd))
    }

    fn open(&self) -> u64 {
        self.guest().stats.tcp_open.load(Ordering::Relaxed)
    }

    pub(super) async fn until_open(&self, want: u64) {
        within(20, &format!("{want} open flows"), async {
            while self.open() != want {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await;
    }
}

pub(super) struct Wire(pub(super) Vec<tokio::task::JoinHandle<()>>);

impl Drop for Wire {
    fn drop(&mut self) {
        for task in &self.0 {
            task.abort();
        }
    }
}

/// A guest stack on the wire of a bench, with a look at what it sends.
pub(super) struct Tap {
    pub(super) io: Arc<wire::PacketFd>,
    seen: Arc<std::sync::Mutex<Seen>>,
    _wire: Wire,
}

#[derive(Default)]
struct Seen {
    /// The number after the last SYN, and the bytes that came after it.
    start: u32,
    bytes: usize,
    /// The last FIN.
    fin: Option<Vec<u8>>,
}

impl Tap {
    pub(super) fn new(bench: &Bench, stack: &NetStack) -> Tap {
        let fd = wire::connect_seqpacket(&bench.dir.path().join("g.sock")).unwrap();
        let io = Arc::new(wire::PacketFd::new(fd).unwrap());
        let seen = Arc::new(std::sync::Mutex::new(Seen::default()));
        let (out, into) = (stack.link_out(), stack.link_in());
        let (send, look, read) = (io.clone(), seen.clone(), io.clone());
        let _wire = Wire(vec![
            tokio::spawn(async move {
                loop {
                    let packet = out.recv().await;
                    if packet[9] == 6 {
                        look.lock().unwrap().packet(&packet);
                    }
                    if send.send(&packet).await.is_err() {
                        return;
                    }
                }
            }),
            tokio::spawn(async move {
                let mut buf = vec![0u8; wire::PACKET_MAX];
                while let Ok(n @ 1..) = read.recv(&mut buf).await {
                    into.push(buf[..n].to_vec());
                }
            }),
        ]);
        Tap { io, seen, _wire }
    }

    /// The bytes that the last flow sent on the wire.
    pub(super) fn sent(&self) -> usize {
        self.seen.lock().unwrap().bytes
    }

    /// Wait for the FIN of the last flow. The reset of a kernel that forgot this
    /// flow: no flag but RST, and the number that the router acknowledged.
    pub(super) async fn forgets(&self) -> Vec<u8> {
        let fin = within(10, "the end of the guest", async {
            loop {
                let fin = self.seen.lock().unwrap().fin.take();
                if let Some(fin) = fin {
                    return fin;
                }
                ms(5).await;
            }
        })
        .await;
        let end = u32::from_be_bytes(fin[24..28].try_into().unwrap());
        let data = fin.len() - 20 - usize::from(fin[32] >> 4) * 4;
        let mut reset = fin[..40].to_vec();
        reset[2..4].copy_from_slice(&40u16.to_be_bytes());
        reset[24..28].copy_from_slice(&end.wrapping_add(data as u32 + 1).to_be_bytes());
        reset[28..32].fill(0);
        (reset[32], reset[33]) = (5 << 4, 0x04);
        reset
    }
}

impl Seen {
    fn packet(&mut self, packet: &[u8]) {
        let seq = u32::from_be_bytes(packet[24..28].try_into().unwrap());
        let head = 20 + usize::from(packet[32] >> 4) * 4;
        if packet[33] & 2 != 0 {
            *self = Seen {
                start: seq.wrapping_add(1),
                ..Seen::default()
            };
            return;
        }
        let bytes = seq.wrapping_sub(self.start) as usize + packet.len() - head;
        self.bytes = self.bytes.max(bytes);
        if packet[33] & 1 != 0 {
            self.fin = Some(packet.to_vec());
        }
    }
}

/// What the other side does after the reset of a guest, before it reads.
#[derive(Clone, Copy, Debug)]
pub(super) enum After {
    Waits,
    Sends,
    Ends,
}

/// A guest whose kernel forgets a closed flow after 300 ms.
pub(super) fn kernel() -> NetStack {
    NetStack::over_link(StackConfig {
        linger: Duration::from_millis(300),
        ..guest_config()
    })
}

pub(super) async fn connect(guest: &NetStack, port: u16) -> pod_netstack::TcpStream {
    let mut stream = guest.connect(at("93.184.216.34", port)).await.unwrap();
    within(5, "the handshake", stream.established())
        .await
        .unwrap();
    stream
}

pub(super) async fn ms(n: u64) {
    tokio::time::sleep(Duration::from_millis(n)).await;
}

/// A guest that answers keeps its flow, however silent the far side is. A
/// guest that is gone loses it after the limit.
#[tokio::test]
async fn a_flow_lives_as_long_as_its_guest() {
    let bench = Bench::new("", Some(SHORT));
    let stack = kernel();
    let wire = bench.attach(&stack);
    let _flow = connect(&stack, 443).await;
    bench.until_open(1).await;
    ms(LONG).await;
    assert_eq!(bench.open(), 1, "a silent flow of a live guest");
    // The packets stop; the wire stays open.
    for task in &wire.0 {
        task.abort();
    }
    let start = std::time::Instant::now();
    bench.until_open(0).await;
    assert!(start.elapsed() < Duration::from_secs(8));
}

/// An address of the net is gone, whole or after its FIN, and the others stay:
/// its flows end at the limit, and a silent flow of a live address stays.
#[tokio::test]
async fn the_flows_of_one_lost_address_end() {
    let bench = Bench::new("", Some(SHORT));
    let stack = kernel();
    let fd = wire::connect_seqpacket(&bench.dir.path().join("g.sock")).unwrap();
    // A filter between the stack and the wire: the packets of the ports in
    // `lost` go nowhere.
    let lost = Arc::new(std::sync::Mutex::new(Vec::<u16>::new()));
    let io = Arc::new(wire::PacketFd::new(fd).unwrap());
    let (out, into) = (stack.link_out(), stack.link_in());
    let passes = |lost: Arc<std::sync::Mutex<Vec<u16>>>, at: usize| {
        move |packet: &[u8]| {
            let port = u16::from_be_bytes([packet[at], packet[at + 1]]);
            !lost.lock().unwrap().contains(&port)
        }
    };
    let (up, down) = (passes(lost.clone(), 20), passes(lost.clone(), 22));
    let send = io.clone();
    let _wire = Wire(vec![
        tokio::spawn(async move {
            loop {
                let packet = out.recv().await;
                if up(&packet) && send.send(&packet).await.is_err() {
                    return;
                }
            }
        }),
        tokio::spawn(async move {
            let mut buf = vec![0u8; wire::PACKET_MAX];
            while let Ok(n @ 1..) = io.recv(&mut buf).await {
                if down(&buf[..n]) {
                    into.push(buf[..n].to_vec());
                }
            }
        }),
    ]);
    let _live = connect(&stack, 443).await;
    let whole = connect(&stack, 443).await;
    let half = connect(&stack, 443).await;
    bench.until_open(3).await;
    half.shutdown();
    ms(150).await;
    *lost.lock().unwrap() = vec![whole.local_addr().port(), half.local_addr().port()];
    bench.until_open(1).await;
    ms(LONG).await;
    assert_eq!(bench.open(), 1, "the flow of the live address");
}

/// A real half-close stays for longer than each limit: the upload is done,
/// and the answer comes late. A flow that the guest closed for good ends when
/// the kernel of the guest forgot it, while the far side stays silent.
#[tokio::test]
async fn a_half_close_stays_and_a_closed_flow_ends() {
    let bench = Bench::new("", Some(SHORT));
    let stack = kernel();
    let _wire = bench.attach(&stack);
    let mut upload = connect(&stack, 443).await;
    upload.write_all(b"the upload").await.unwrap();
    upload.shutdown();
    let closed = connect(&stack, 443).await;
    bench.until_open(2).await;
    drop(closed);
    bench.until_open(1).await;
    ms(LONG).await;
    assert_eq!(bench.open(), 1, "the half-closed flow");
    let mut far = bench.far.ends.lock().unwrap().remove(0);
    let mut got = [0u8; 10];
    far.read_exact(&mut got).await.unwrap();
    far.write_all(b"late").await.unwrap();
    drop(far);
    let mut answer = String::new();
    within(5, "the answer", upload.read_to_string(&mut answer))
        .await
        .unwrap();
    assert_eq!(answer, "late");
    bench.until_open(0).await;
}

/// A guest sends its bytes, closes and forgets the flow, and the far side reads
/// later: it gets each byte, then a clean end, also after an answer that nobody
/// takes. The flow frees its place when the far side has the bytes.
#[tokio::test]
async fn a_slow_far_side_gets_each_byte_of_a_guest_that_closed() {
    // More than the far side takes with no read, and less than the router holds.
    const BYTES: usize = 120_000;
    let limits = Limits {
        gone: Duration::from_secs(60),
        ..SHORT
    };
    for answers in [false, true] {
        let bench = Bench::new("", Some(limits));
        let stack = kernel();
        let _wire = bench.attach(&stack);
        let mut upload = connect(&stack, 443).await;
        let sent: Vec<u8> = (0..BYTES).map(|n| (n % 251) as u8).collect();
        within(10, "the upload", upload.write_all(&sent))
            .await
            .unwrap();
        // The kernel of the guest forgets the flow, and the router asks.
        drop(upload);
        ms(3000).await;
        assert_eq!(bench.open(), 1, "the far side did not take the bytes");
        let mut far = bench.far.ends.lock().unwrap().remove(0);
        if answers {
            far.write_all(b"an answer").await.unwrap();
        }
        let mut got = vec![0u8; BYTES];
        let read = within(10, "the bytes", far.read_exact(&mut got)).await;
        assert!(read.is_ok() && got == sent, "answers {answers}: {read:?}");
        bench.until_open(0).await;
        // The far side stays open for its answer.
        far.write_all(b"one more").await.unwrap();
        assert_eq!(far.read(&mut got).await.unwrap(), 0, "answers {answers}");
    }
}

/// The guest sent everything, closed and forgot the flow, and a reset of its
/// kernel comes while the router still holds bytes for a slow far side. The far
/// side gets each byte, then the end, also when it sends or closes before it
/// reads.
#[tokio::test]
async fn a_reset_after_the_end_of_an_upload_loses_no_byte() {
    let bench = Bench::new("", None);
    let stack = NetStack::over_link(guest_config());
    let tap = Tap::new(&bench, &stack);
    // What all buffers hold for a far side that does not read.
    let mut first = connect(&stack, 443).await;
    let block = vec![0u8; 16 * 1024];
    while let Ok(n) = tokio::time::timeout(Duration::from_secs(1), first.write(&block)).await {
        n.unwrap();
    }
    let holds = tap.sent();
    assert!(holds > 150_000, "{holds}");
    first.abort();
    bench.far.ends.lock().unwrap().clear();
    bench.until_open(0).await;
    let sent: Vec<u8> = (0..holds - 20_000).map(|n| (n % 251) as u8).collect();
    for then in [After::Waits, After::Sends, After::Ends] {
        let mut upload = connect(&stack, 443).await;
        within(10, "the upload", upload.write_all(&sent))
            .await
            .unwrap();
        drop(upload);
        let reset = tap.forgets().await;
        ms(300).await;
        assert_eq!(bench.open(), 1);
        // The kernel answers each segment of the router with one.
        for _ in 0..2 {
            tap.io.send(&reset).await.unwrap();
            ms(200).await;
        }
        let mut far = bench.far.ends.lock().unwrap().remove(0);
        match then {
            After::Waits => {}
            After::Sends => far.write_all(b"one more").await.unwrap(),
            After::Ends => far.shutdown().await.unwrap(),
        }
        ms(200).await;
        let mut got = Vec::new();
        let read = within(20, "the bytes", far.read_to_end(&mut got)).await;
        assert!(
            read.is_ok() && got == sent,
            "{then:?}: {} of {} bytes, {read:?}",
            got.len(),
            sent.len()
        );
        bench.until_open(0).await;
    }
}

/// A guest closes its side, the far side sends its bytes and closes, and the
/// guest reads later than the linger of the stack: it gets each byte, then a
/// clean end. The flow keeps its place until then. A reset with a wrong number
/// from a neighbour does not end it.
#[tokio::test]
async fn a_guest_that_closed_first_and_reads_late_gets_each_byte() {
    let limits = Limits {
        gone: Duration::from_secs(60),
        ..SHORT
    };
    let bench = Bench::new("    tcp_buffer: 1048576\n", Some(limits));
    let stack = NetStack::over_link(StackConfig {
        tcp_buffer: 32 * 1024,
        ..guest_config()
    });
    let fd = wire::connect_seqpacket(&bench.dir.path().join("g.sock")).unwrap();
    let neighbour = wire::PacketFd::new(fd.try_clone().unwrap()).unwrap();
    let _wire = Wire(join(&stack, fd));
    // The bytes that go on their way with no read of the guest: the guest and
    // the router hold them. Some less, so that the router has the end too.
    let full = connect(&stack, 443).await;
    let mut far = bench.far.ends.lock().unwrap().remove(0);
    let mut most = 0;
    let piece = [7u8; 4096];
    while let Ok(Ok(())) =
        tokio::time::timeout(Duration::from_millis(700), far.write_all(&piece)).await
    {
        most += piece.len();
    }
    drop((full, far));
    bench.until_open(0).await;
    let bytes = most - 400 * 1024;
    let mut download = connect(&stack, 443).await;
    download.shutdown();
    bench.until_open(1).await;
    let mut far = bench.far.ends.lock().unwrap().remove(0);
    let sent: Vec<u8> = (0..bytes).map(|n| (n % 251) as u8).collect();
    within(10, "the answer", far.write_all(&sent))
        .await
        .unwrap();
    drop(far);
    for number in [1u32, 77_777, 0x8000_0000] {
        let mut rst = vec![0u8; 40];
        rst[0] = 0x45;
        rst[3] = 40;
        rst[8] = 64;
        rst[9] = 6;
        rst[12..16].copy_from_slice(&[10, 66, 0, 4]);
        rst[16..20].copy_from_slice(&[93, 184, 216, 34]);
        rst[20..22].copy_from_slice(&download.local_addr().port().to_be_bytes());
        rst[22..24].copy_from_slice(&443u16.to_be_bytes());
        rst[24..28].copy_from_slice(&number.to_be_bytes());
        rst[32] = 5 << 4;
        rst[33] = 0x04;
        neighbour.send(&rst).await.unwrap();
    }
    ms(2500).await;
    let waits = bench.open();
    let mut got = Vec::new();
    let read = within(10, "the bytes", download.read_to_end(&mut got)).await;
    assert!(
        read.is_ok() && got == sent,
        "{} of {bytes} bytes, {read:?}",
        got.len()
    );
    assert_eq!(waits, 1, "the place while the bytes wait");
    bench.until_open(0).await;
}

/// A guest that is gone after its FIN: the stream of the stack shows neither
/// a reset nor a time-out, and the flow ends at the limit.
#[tokio::test]
async fn a_half_closed_flow_of_a_lost_guest_ends() {
    let bench = Bench::new("", Some(SHORT));
    let stack = kernel();
    let wire = bench.attach(&stack);
    let flow = connect(&stack, 443).await;
    bench.until_open(1).await;
    flow.shutdown();
    ms(150).await;
    for task in &wire.0 {
        task.abort();
    }
    ms(200).await;
    assert_eq!(bench.open(), 1);
    bench.until_open(0).await;
}

/// A peer that keeps the wire open and never reads it: the queue of the wire
/// is full, and the stack cannot ask. The flows end at the limit all the same.
#[tokio::test]
async fn the_flows_of_a_peer_that_reads_nothing_end() {
    const FLOWS: u64 = 100;
    let bench = Bench::new("", Some(SHORT));
    let stack = kernel();
    let wire = bench.attach(&stack);
    let mut flows = Vec::new();
    for _ in 0..FLOWS {
        flows.push(connect(&stack, 443).await);
    }
    bench.until_open(FLOWS).await;
    drop(wire);
    let deaf = wire::connect_seqpacket(&bench.dir.path().join("g.sock")).unwrap();
    // The far ends fill the queue.
    for far in bench.far.ends.lock().unwrap().iter_mut() {
        let _ = futures::FutureExt::now_or_never(far.write_all(&[7; 60_000]));
    }
    ms(300).await;
    assert_eq!(bench.open(), FLOWS);
    bench.until_open(0).await;
    drop(deaf);
}

/// The same guest with a new wire keeps its flows, whole and half closed, and
/// they carry bytes. Another kernel at the same address does not have them:
/// the keepalive ends them in two rounds, long before the limit of a guest
/// that is gone.
#[tokio::test]
async fn a_new_wire_keeps_the_flows_of_the_same_guest_only() {
    let limits = Limits {
        every: Duration::from_millis(500),
        gone: Duration::from_secs(60),
        ..SHORT
    };
    let bench = Bench::new("", Some(limits));
    let first = kernel();
    let wire = bench.attach(&first);
    let mut flows = Vec::new();
    for n in 0..40 {
        let flow = connect(&first, 443).await;
        if n % 4 == 0 {
            flow.shutdown();
        }
        flows.push(flow);
    }
    bench.until_open(40).await;
    drop(wire);
    ms(100).await;
    let wire = bench.attach(&first);
    ms(2500).await;
    assert_eq!(bench.open(), 40, "the same guest");
    let far = bench.far.ends.lock().unwrap().remove(7);
    let (_keep, mut far) = tokio::io::split(far);
    far.write_all(b"more").await.unwrap();
    let mut seen = 0;
    for flow in &mut flows {
        let mut got = [0u8; 4];
        let read = tokio::time::timeout(Duration::from_millis(50), flow.read_exact(&mut got));
        seen += usize::from(matches!(read.await, Ok(Ok(_))));
    }
    assert_eq!(seen, 1, "the flow carries bytes after the change");
    drop(wire);
    let other = kernel();
    let _wire = bench.attach(&other);
    let start = std::time::Instant::now();
    bench.until_open(0).await;
    // Two rounds, and the time of a loaded host.
    let took = start.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
    let _new = connect(&other, 443).await;
    bench.until_open(1).await;
}

/// The router sends no packet of its own for the open flows to a new wire: a
/// connection tracker in the guest (a NAT) can reset a flow for a packet with
/// other numbers than the ones of the flow.
#[tokio::test]
async fn a_new_wire_gets_no_packet_for_the_silent_flows() {
    let bench = Bench::new("", None);
    let stack = kernel();
    let wire = bench.attach(&stack);
    let mut flows = Vec::new();
    for _ in 0..5 {
        flows.push(connect(&stack, 443).await);
    }
    bench.until_open(5).await;
    ms(200).await;
    drop(wire);
    let fd = wire::connect_seqpacket(&bench.dir.path().join("g.sock")).unwrap();
    let io = wire::PacketFd::new(fd).unwrap();
    let mut buf = vec![0u8; wire::PACKET_MAX];
    let got = tokio::time::timeout(Duration::from_secs(1), io.recv(&mut buf)).await;
    assert!(got.is_err(), "a packet of {got:?} bytes");
    assert_eq!(bench.open(), 5);
}
/// At the limit of flows: a silent half-closed flow goes for a new one, and
/// the counter names it. With no such flow, the SYN waits.
#[tokio::test]
async fn a_silent_flow_goes_for_a_new_one_at_the_limit() {
    let bench = Bench::new("    flows: 2\n", None);
    let stack = kernel();
    let _wire = bench.attach(&stack);
    let half = connect(&stack, 443).await;
    half.shutdown();
    let _whole = connect(&stack, 443).await;
    bench.until_open(2).await;
    let stats = &bench.guest().stats;
    let mut third = stack.connect(at("93.184.216.34", 443)).await.unwrap();
    ms(300).await;
    assert_eq!(stats.tcp_ended_for_new.load(Ordering::Relaxed), 0);
    assert!(stats.tcp_syn_dropped.load(Ordering::Relaxed) >= 1);
    // The time of the flows goes on, the one of the stack does not.
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(61)).await;
    tokio::time::resume();
    within(5, "the third flow", third.established())
        .await
        .unwrap();
    assert_eq!(stats.tcp_ended_for_new.load(Ordering::Relaxed), 1);
    bench.until_open(2).await;
}

/// At the limit of the guest, a new flow of a source does not end a silent
/// flow of a source with fewer flows. It ends one of a source with more.
#[tokio::test]
async fn a_source_keeps_its_flows_from_a_larger_one() {
    let bench = Bench::new("    flows: 3\n", None);
    let fd = wire::connect_seqpacket(&bench.dir.path().join("g.sock")).unwrap();
    let io = Arc::new(wire::PacketFd::new(fd).unwrap());
    let small = kernel();
    let large = NetStack::over_link(StackConfig {
        local_v4: "10.66.0.5".parse().unwrap(),
        ..guest_config()
    });
    let mut tasks = Vec::new();
    for out in [small.link_out(), large.link_out()] {
        let io = io.clone();
        tasks.push(tokio::spawn(async move {
            while io.send(&out.recv().await).await.is_ok() {}
        }));
    }
    let into = [small.link_in(), large.link_in()];
    tasks.push(tokio::spawn(async move {
        let mut buf = vec![0u8; wire::PACKET_MAX];
        while let Ok(n @ 1..) = io.recv(&mut buf).await {
            into[usize::from(buf[19] == 5)].push(buf[..n].to_vec());
        }
    }));
    let _wire = Wire(tasks);
    let quiet = connect(&small, 443).await;
    quiet.shutdown();
    let mut flows = vec![connect(&large, 443).await, connect(&large, 443).await];
    bench.until_open(3).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(61)).await;
    tokio::time::resume();
    let stats = &bench.guest().stats;
    let ended = || stats.tcp_ended_for_new.load(Ordering::Relaxed);
    let mut more = large.connect(at("93.184.216.34", 443)).await.unwrap();
    ms(1500).await;
    assert_eq!(ended(), 0, "the flow of the small source");
    assert!(stats.tcp_syn_dropped.load(Ordering::Relaxed) >= 1);
    // A silent flow of the large source goes for its new one.
    flows.pop().unwrap().shutdown();
    ms(100).await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(61)).await;
    tokio::time::resume();
    within(8, "the new flow", more.established()).await.unwrap();
    assert_eq!(ended(), 1);
    drop(quiet);
}

/// A guest sent all, closed and forgot its flow (T-1013). The other side takes the bytes
/// for longer than the limit of a guest that is gone: it gets each one and a clean end.
/// In that time, the guest opens a new flow from the same port to the same target.
#[tokio::test]
async fn a_forgotten_flow_has_time_for_its_bytes_and_frees_its_port() {
    use super::abort_tests::{fills, sends};
    use super::publish_tcp_tests::{asks, published};
    crate::test_host::need_loopback!();
    /// Read some bytes at a time for three times the limit, then the rest.
    async fn reads<R>(far: &mut R, mut got: Vec<u8>, sent: &[u8], what: &str)
    where
        R: tokio::io::AsyncRead + Unpin,
    {
        let mut buf = vec![0u8; 4096];
        let start = tokio::time::Instant::now();
        while start.elapsed() < SHORT.gone * 3 {
            let n = far.read(&mut buf).await.expect(what);
            got.extend(&buf[..n]);
            ms(500).await;
        }
        let end = within(10, what, far.read_to_end(&mut got)).await;
        let same = got == sent;
        assert!(end.is_ok() && same, "{what}: {} bytes, {end:?}", got.len());
    }
    // Its kernel forgets a closed flow. On a busy host, the FIN needs some time before.
    let forgets = || {
        NetStack::over_link(StackConfig {
            linger: Duration::from_secs(2),
            ..guest_config()
        })
    };
    let sent: Vec<u8> = (0..170_000).map(|n| (n % 251) as u8).collect();

    let bench = Bench::new("", Some(SHORT));
    let stack = forgets();
    let tap = Tap::new(&bench, &stack);
    let mut upload = connect(&stack, 443).await;
    let port = upload.local_addr().port();
    upload.write_all(&sent).await.unwrap();
    drop(upload);
    let reset = tap.forgets().await;
    ms(300).await;
    tap.io.send(&reset).await.unwrap();
    let mut far = bench.far.ends.lock().unwrap().remove(0);
    drop(tap);
    let next = NetStack::over_link(guest_config());
    let _wire = bench.attach(&next);
    let again = async {
        ms(300).await;
        let mut new = next
            .connect_from(at("93.184.216.34", 443), port)
            .await
            .unwrap();
        within(3, "the new flow", new.established()).await.unwrap();
        new.write_all(b"new").await.unwrap();
        let mut other = bench.far.ends.lock().unwrap().remove(0);
        let mut got = [0; 3];
        let read = other.read_exact(&mut got);
        within(3, "its bytes", read).await.unwrap();
        assert_eq!(&got, b"new");
        new
    };
    let (_, _new) = tokio::join!(reads(&mut far, Vec::new(), &sent, "the upload"), again);
    drop(far);
    bench.until_open(1).await;

    let (bench, port) = published(GUEST, Some(SHORT));
    let stack = forgets();
    let mut service = stack.listen(at(GUEST, 22)).await.unwrap();
    let tap = Tap::new(&bench, &stack);
    // What all buffers hold for a client that does not read.
    let first = asks(port, false).await;
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    let holds = fills(&mut served, &tap).await;
    served.abort();
    drop(first);
    let mut client = asks(port, false).await;
    let mut served = within(5, "the service", service.accept()).await.unwrap();
    let sent = sent.repeat(holds / sent.len() + 1);
    let sent = &sent[..holds - 20_000];
    let got = sends(&mut served, &tap, sent, &mut client).await;
    drop(served);
    let reset = tap.forgets().await;
    ms(300).await;
    tap.io.send(&reset).await.unwrap();
    reads(&mut client, got, sent, "the client").await;
}
