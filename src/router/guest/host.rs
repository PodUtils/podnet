//! The interface addresses of the router namespace.

use std::io;
use std::net::IpAddr;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::Duration;

use pod_netstack::guard::HostAddrs;
use tokio::io::{unix::AsyncFd, Interest};

const INTERVAL: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(super) struct Host {
    state: OnceLock<Arc<RwLock<List>>>,
    task: OnceLock<tokio::task::JoinHandle<()>>,
}

#[derive(Default)]
struct List {
    addresses: Option<HostAddrs>,
    warned: bool,
}

impl List {
    fn update(&mut self, result: io::Result<Vec<IpAddr>>) {
        match result {
            Ok(addrs) => {
                self.addresses = Some(HostAddrs::new(addrs));
                self.warned = false;
            }
            Err(e) if !self.warned => {
                tracing::warn!(kind = "route.guest", "cannot read the host addresses: {e}");
                self.warned = true;
            }
            Err(_) => {}
        }
    }
}

impl Host {
    fn state(&self) -> &Arc<RwLock<List>> {
        self.state.get_or_init(|| {
            let mut list = List::default();
            list.update(crate::transfer::connect::interface_addresses());
            Arc::new(RwLock::new(list))
        })
    }

    pub(super) fn load(&self) {
        self.state();
    }

    pub(super) fn addresses(&self) -> Vec<IpAddr> {
        let list = self.state().read().unwrap_or_else(|e| e.into_inner());
        list.addresses
            .as_ref()
            .map(|a| a.addrs().to_vec())
            .unwrap_or_default()
    }

    pub(super) fn contains(&self, ips: impl IntoIterator<Item = IpAddr>) -> bool {
        let list = self.state().read().unwrap_or_else(|e| e.into_inner());
        list.addresses
            .as_ref()
            .is_none_or(|a| ips.into_iter().any(|ip| a.contains(ip)))
    }

    #[cfg(test)]
    pub(super) fn replace(&self, result: io::Result<Vec<IpAddr>>) {
        self.state()
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .update(result);
    }

    pub(super) fn watch(&self) {
        self.task.get_or_init(|| {
            let state = self.state().clone();
            // Subscribe before the read so a change during the read wakes the task.
            let mut events = subscribe().ok();
            let refresh = move || {
                let result = crate::transfer::connect::interface_addresses();
                state
                    .write()
                    .unwrap_or_else(|e| e.into_inner())
                    .update(result);
            };
            refresh();
            tokio::spawn(async move {
                loop {
                    if let Some(ref fd) = events {
                        if matches!(tokio::time::timeout(INTERVAL, event(fd)).await, Ok(Err(_))) {
                            events = None;
                        }
                    } else {
                        tokio::time::sleep(INTERVAL).await;
                        events = subscribe().ok();
                    }
                    refresh();
                }
            })
        });
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
}

fn subscribe() -> io::Result<AsyncFd<OwnedFd>> {
    // SAFETY: socket takes constant arguments and returns a new descriptor.
    let fd = unsafe {
        libc::socket(
            libc::AF_NETLINK,
            libc::SOCK_RAW | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            libc::NETLINK_ROUTE,
        )
    };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: fd is open and has one owner.
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    // SAFETY: zero is valid for each field. The kernel assigns the port.
    let mut addr: libc::sockaddr_nl = unsafe { std::mem::zeroed() };
    addr.nl_family = libc::AF_NETLINK as _;
    addr.nl_groups = (libc::RTMGRP_IPV4_IFADDR | libc::RTMGRP_IPV6_IFADDR) as _;
    // SAFETY: addr has the type and length that bind takes.
    let result = unsafe {
        libc::bind(
            fd.as_raw_fd(),
            std::ptr::from_ref(&addr).cast(),
            std::mem::size_of_val(&addr) as _,
        )
    };
    if result < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the nonblocking socket stays open in its OwnedFd until deregistration.
    unsafe { AsyncFd::register_with_interest(fd, Interest::READABLE) }.map_err(io::Error::from)
}

async fn event(fd: &AsyncFd<OwnedFd>) -> io::Result<()> {
    fd.async_io(Interest::READABLE, |fd| {
        let mut byte = 0u8;
        // SAFETY: recv writes at most one byte. Each datagram requests a full read.
        let n = unsafe { libc::recv(fd.as_raw_fd(), std::ptr::from_mut(&mut byte).cast(), 1, 0) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    })
    .await
}
