//! A guest of a `unix-eth:` wire for the tests: a stack of its own at
//! 192.168.127.2 that answers ARP and serves a banner on TCP port 22, as
//! the sshd of a User-Mode Linux guest does.

use std::net::Ipv4Addr;
use std::os::fd::{AsRawFd as _, OwnedFd};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use pod_netstack::{NetStack, StackConfig, Subnet};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

pub const GUEST: Ipv4Addr = Ipv4Addr::new(192, 168, 127, 2);
const MAC: [u8; 6] = [0x5a, 0x94, 0xef, 0xe4, 0x0c, 0xee];
const ROUTER_MAC: [u8; 6] = pod_hold::netns::GATEWAY_MAC;

/// One guest: its connections and the bytes that came to it.
pub struct SimGuest {
    pub accepted: Arc<AtomicUsize>,
    pub got: Arc<Mutex<Vec<u8>>>,
    /// The datagrams that came to UDP port 41641.
    pub udp: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    _stack: NetStack,
    tasks: Vec<tokio::task::JoinHandle<()>>,
    reader: Option<std::thread::JoinHandle<()>>,
    fd: Arc<OwnedFd>,
}

fn send(fd: &OwnedFd, frame: &[u8]) {
    // SAFETY: `frame` is valid for its length.
    unsafe {
        libc::send(
            fd.as_raw_fd(),
            frame.as_ptr().cast(),
            frame.len(),
            libc::MSG_NOSIGNAL,
        )
    };
}

impl SimGuest {
    /// Connect to the wire at `path` and serve `banner` on port 22.
    pub async fn attach(path: &Path, banner: &'static [u8]) -> SimGuest {
        let fd = Arc::new(crate::router::guest::wire::connect_seqpacket(path).expect("the wire"));
        let stack = NetStack::over_link(StackConfig {
            // The stack also owns the `.1` of its subnet (its gateway): a
            // subnet away from the net of the router, with each address on
            // the link, keeps 192.168.127.1 on the far side.
            subnet: Subnet {
                v4: Ipv4Addr::new(10, 99, 99, 0),
                v4_prefix: 0,
                ..Subnet::default()
            },
            local_v4: GUEST,
            mtu: 1500,
            ..StackConfig::default()
        });
        let (link_in, link_out) = (stack.link_in(), stack.link_out());
        let stop = Arc::new(AtomicBool::new(false));
        let reader = {
            let (fd, stop) = (fd.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut buf = vec![0u8; 70000];
                while !stop.load(Ordering::SeqCst) {
                    // SAFETY: `buf` is valid for its length.
                    let n = unsafe {
                        libc::recv(
                            fd.as_raw_fd(),
                            buf.as_mut_ptr().cast(),
                            buf.len(),
                            libc::MSG_DONTWAIT,
                        )
                    };
                    if n <= 0 {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        continue;
                    }
                    let frame = &buf[..n as usize];
                    if frame.len() < 14 {
                        continue;
                    }
                    match [frame[12], frame[13]] {
                        [0x08, 0x06]
                            if frame.len() >= 42
                                && frame[21] == 1
                                && frame[38..42] == GUEST.octets() =>
                        {
                            let mut reply = frame[6..12].to_vec();
                            reply.extend_from_slice(&MAC);
                            reply.extend_from_slice(&[0x08, 0x06, 0, 1, 8, 0, 6, 4, 0, 2]);
                            reply.extend_from_slice(&MAC);
                            reply.extend_from_slice(&GUEST.octets());
                            reply.extend_from_slice(&frame[22..28]);
                            reply.extend_from_slice(&frame[28..32]);
                            send(&fd, &reply);
                        }
                        [0x08, 0x00] => {
                            link_in.push(frame[14..].to_vec());
                        }
                        _ => {}
                    }
                }
            })
        };
        let writer = {
            let fd = fd.clone();
            tokio::spawn(async move {
                loop {
                    let packet = link_out.recv().await;
                    let mut frame = ROUTER_MAC.to_vec();
                    frame.extend_from_slice(&MAC);
                    frame.extend_from_slice(&[0x08, 0x00]);
                    frame.extend_from_slice(&packet);
                    send(&fd, &frame);
                }
            })
        };
        let udp = Arc::new(AtomicUsize::new(0));
        let mut sock = stack.bind_udp((GUEST, 41641)).await.expect("port 41641");
        let counter = {
            let udp = udp.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 2048];
                while sock.recv_from(&mut buf).await.is_ok() {
                    udp.fetch_add(1, Ordering::SeqCst);
                }
            })
        };
        let accepted = Arc::new(AtomicUsize::new(0));
        let got = Arc::new(Mutex::new(Vec::new()));
        let mut listener = stack.listen((GUEST, 22)).await.expect("port 22");
        let server = {
            let (accepted, got) = (accepted.clone(), got.clone());
            tokio::spawn(async move {
                while let Ok(mut stream) = listener.accept().await {
                    accepted.fetch_add(1, Ordering::SeqCst);
                    let got = got.clone();
                    tokio::spawn(async move {
                        let _ = stream.write_all(banner).await;
                        let mut buf = [0u8; 4096];
                        while let Ok(n) = stream.read(&mut buf).await {
                            if n == 0 {
                                break;
                            }
                            got.lock().unwrap().extend_from_slice(&buf[..n]);
                        }
                    });
                }
            })
        };
        SimGuest {
            accepted,
            got,
            udp,
            stop,
            _stack: stack,
            tasks: vec![writer, server, counter],
            reader: Some(reader),
            fd,
        }
    }

    /// The guest goes: its connection to the wire closes.
    pub fn leave(mut self) {
        self.close();
    }

    fn close(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for t in &self.tasks {
            t.abort();
        }
        if let Some(r) = self.reader.take() {
            let _ = r.join();
        }
        // SAFETY: shutdown() on a descriptor that this value holds.
        unsafe { libc::shutdown(self.fd.as_raw_fd(), libc::SHUT_RDWR) };
    }
}

impl Drop for SimGuest {
    fn drop(&mut self) {
        self.close();
    }
}
